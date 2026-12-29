//! The editor's server, as the page and the game's plugin see it: HTTP on one side, request files on the other.

mod common;

use std::fs;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use common::*;
use serde_json::{json, Value};
use tasurf::bake::{bake_inputs, content_hash, f32r, read_baked, BakedFile};
use tasurf::buttons::IN_JUMP;
use tasurf::camera::CAM_MARGIN;
use tasurf::config::Config;
use tasurf::editor::{make_server, serve_on, Editor};
use tasurf::interp::wrap_degrees;

/// A server with one timeline, "ed", and a game folder with no game in it.
struct Server {
    root: Temp,
    data: PathBuf,
    at: SocketAddr,
}

fn doc() -> Value {
    with(
        &ops_doc(),
        json!({"length": 50, "yaw": {"keys": [[0, 90.0], [40, 120.0, "smooth"]]}, "pitch": {"keys": [[0, 0.0]]},
                            "keys": [{"key": "W", "from": 0, "to": 10}, ["d", 12, 20]]}),
    )
}

impl Server {
    fn new() -> Server {
        let root = Temp::new();
        root.write("timelines/ed.json", doc().to_string());
        let cstrike = root.0.join("cstrike");
        let data = cstrike.join("addons").join("sourcemod").join("data").join("tasurf");
        for dir in ["runs", "baked", "requests", "starts"] {
            fs::create_dir_all(data.join(dir)).unwrap();
        }
        let cfg = Config { cstrike_dir: Some(cstrike.display().to_string()), spcomp: None };
        let editor = Editor::new(root.0.join("timelines"), cfg, Some(root.0.join("out")));
        let listener = make_server(0).unwrap();
        let at = listener.local_addr().unwrap();
        std::thread::spawn(move || serve_on(listener, Arc::new(editor)));
        Server { root, data, at }
    }

    fn send(&self, request: String) -> Value {
        let mut stream = TcpStream::connect(self.at).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        stream.write_all(request.as_bytes()).unwrap();
        let mut answer = Vec::new();
        stream.read_to_end(&mut answer).unwrap();
        let answer = String::from_utf8(answer).unwrap();
        let (head, body) = answer.split_once("\r\n\r\n").unwrap();
        assert!(head.starts_with("HTTP/1") && head.contains(" 200 "), "{answer}");
        serde_json::from_str(body).unwrap()
    }

    fn get(&self, path: &str) -> Value {
        self.send(format!("GET {path} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n\r\n", self.at))
    }

    fn post(&self, path: &str, body: Value) -> Value {
        let (at, body) = (self.at, body.to_string());
        let head = "Content-Type: application/json\r\nConnection: close";
        self.send(format!("POST {path} HTTP/1.1\r\nHost: {at}\r\n{head}\r\nContent-Length: {}\r\n\r\n{body}", body.len()))
    }

    /// A request that has to work; its answer.
    #[track_caller]
    fn done(&self, path: &str, body: Value) -> Value {
        let answer = self.post(path, body);
        assert_eq!(answer["error"], json!(null));
        answer
    }

    #[track_caller]
    fn fails(&self, path: &str, body: Value, why: &str) {
        let error = self.post(path, body)["error"].to_string();
        assert!(error.contains(why), "{error}");
    }

    fn read(&self, rel: &str) -> String {
        fs::read_to_string(self.data.join(rel)).unwrap()
    }

    fn write(&self, rel: &str, text: &str) {
        fs::write(self.data.join(rel), text).unwrap();
    }

    fn remove(&self, rel: &str) {
        fs::remove_file(self.data.join(rel)).unwrap();
    }

    fn saved(&self, name: &str) -> Value {
        serde_json::from_str(&fs::read_to_string(self.root.0.join("timelines").join(format!("{name}.json"))).unwrap()).unwrap()
    }

    /// The plugin's heartbeat, last written `age` seconds ago (negative: from now).
    fn beat(&self, text: &str, age: i64) {
        self.write("requests/heartbeat.txt", text);
        let now = SystemTime::now();
        let by = Duration::from_secs(age.unsigned_abs());
        let then = if age < 0 { now + by } else { now - by };
        fs::File::options().write(true).open(self.data.join("requests/heartbeat.txt")).unwrap().set_modified(then).unwrap();
    }

    fn request(&self, id: &Value) -> Value {
        self.get(&format!("/api/request?id={}", id.as_str().unwrap()))
    }
}

/// `ed` with a jump added.
fn jumping() -> Value {
    let mut doc = doc();
    doc["keys"].as_array_mut().unwrap().push(json!({"key": "jump", "from": 30, "to": 31}));
    doc
}

const IDLE: &str = "map surf_test\nplayer alive\nmode edit\nbot ready\nstate idle\nready yes\ntime 0\n";

#[test]
fn open_edit_save_and_run() {
    let s = Server::new();
    assert_eq!(s.get("/api/list")["timelines"], json!(["ed"]));
    let state = s.get("/api/open?name=ed");
    assert_eq!((&state["error"], &state["run"]), (&json!(null), &json!(null)));
    assert_eq!(state["preview"]["yaw_u"].as_array().unwrap().len(), 50);

    let keys = &edits_of(&jumping())["keys"];
    let up = s.done("/api/update", json!({"name": "ed", "doc": state["doc"], "edits": {"keys": keys}}));
    assert_eq!(up["preview"]["buttons"][30], json!(IN_JUMP));
    s.fails("/api/update", json!({"name": "ed", "doc": state["doc"], "edits": {"length": 5}}), "outside the timeline");
    s.done("/api/save", json!({"name": "ed", "doc": up["doc"]}));
    assert!(s.saved("ed")["keys"].as_array().unwrap().contains(&json!({"key": "jump", "from": 30, "to": 31})));

    let id = s.done("/api/run", json!({"name": "ed", "doc": up["doc"]}))["id"].clone();
    assert_eq!(s.read("requests/request.txt"), format!("id {}\nload ed\nrun\n", id.as_str().unwrap()));
    read_baked(&s.read("baked/ed.tas")).unwrap();
    assert_eq!(s.request(&id)["state"], json!("waiting"));
    s.remove("requests/request.txt"); // the plugin takes it, and later answers
    assert_eq!(s.request(&id)["state"], json!("running"));
    s.write(&format!("requests/{}.result", id.as_str().unwrap()), "status complete\ncsv ed_001.csv\ndetail x y\n");
    let done = s.request(&id);
    assert_eq!([&done["state"], &done["status"], &done["csv"], &done["detail"]], ["done", "complete", "ed_001.csv", "x y"]);
}

#[test]
fn tick_operations_answer_with_the_new_timeline() {
    let s = Server::new();
    let doc = ops_doc();
    let op = |op: Value| s.post("/api/op", json!({"name": "ed", "doc": doc, "edits": edits_of(&doc), "op": op}));
    let out = op(json!({"op": "insert", "at": 10, "count": 5}));
    assert_eq!((&out["error"], &out["norm"]["length"], &out["doc"]["length"]), (&json!(null), &json!(125), &json!(125)));
    assert!(out["message"].as_str().unwrap().contains("inserted 5"));
    assert!(op(json!({"op": "insert", "at": 500, "count": 5}))["error"].as_str().unwrap().contains("outside"));
}

#[test]
fn a_preview_doesnt_save_and_the_newest_request_wins() {
    let s = Server::new();
    let plain = s.get("/api/open?name=ed");
    let state = |doc: &Value| s.done("/api/state", json!({"name": "ed", "doc": doc}));
    let hash = state(&jumping())["hash"].clone();
    assert_ne!(hash, plain["hash"]);
    let ask = || s.done("/api/preview", json!({"name": "ed", "doc": jumping()}))["id"].clone();
    let first = ask();
    assert_eq!(s.read("requests/request.txt"), format!("id {}\nload ed.preview\npreview\n", first.as_str().unwrap()));
    read_baked(&s.read("baked/ed.preview.tas")).unwrap();
    assert_eq!(s.saved("ed"), doc());

    let second = ask();
    assert_eq!(s.request(&first)["status"], json!("superseded"));
    assert_eq!(s.request(&second)["state"], json!("waiting"));
    let run = s.done("/api/run", json!({"name": "ed", "doc": jumping()}))["id"].clone();
    s.fails("/api/preview", json!({"name": "ed", "doc": jumping()}), "hasn't picked up"); // a run isn't replaced
    s.remove("requests/request.txt");
    // taken and never answered while the game says it's idle: lost, once the heartbeat is later than the request
    s.beat(&format!("version 0.6.0\n{IDLE}"), 0);
    assert_eq!(s.request(&run)["state"], json!("running"));
    s.beat(&format!("version 0.6.0\n{IDLE}"), -5);
    assert_eq!(s.request(&run)["status"], json!("lost"));

    s.write("runs/ed.preview.csv", &run_csv(&simulate(50, |_| 90.0, nothing), &[("name", "ed"), ("baked_hash", hash.as_str().unwrap())]));
    let fresh = state(&jumping());
    assert_eq!((&fresh["pv"]["hash"], &fresh["runs"]), (&hash, &json!([])));
    assert_eq!(fresh["pv"]["x"].as_array().unwrap().len(), 50);
    let stale = state(&doc());
    assert_ne!(stale["pv"]["hash"], stale["hash"]);
}

/// Once the game has played these inputs, runs and previews bake the camera replays show: the yaw played on
/// auto-strafe, smoothed. Only for a plugin that shows it (0.15), and not for the lead-in of a recording.
#[test]
fn runs_bake_the_auto_strafe_camera() {
    let s = Server::new();
    let strafing = with(&doc(), json!({"strafe": [{"from": 10, "to": 30}], "camera_smoothing": "strafe"}));
    let hash = s.done("/api/state", json!({"name": "ed", "doc": strafing}))["hash"].as_str().unwrap().to_string();
    s.beat(&format!("version 0.15.0\n{IDLE}"), 0);
    let bake = |path: &str, file: &str, doc: &Value| -> BakedFile {
        s.done(path, json!({"name": "ed", "doc": doc, "at": 40}));
        s.remove("requests/request.txt");
        read_baked(&s.read(&format!("baked/{file}.tas"))).unwrap()
    };
    let run = |doc: &Value| bake("/api/run", "ed", doc);
    assert_eq!(run(&strafing).view_yaw, None);
    let rows = simulate(
        50,
        |t| {
            90.0 + if !(10.0..30.0).contains(&t) {
                0.0
            } else if t % 2.0 == 1.0 {
                1.0
            } else {
                -1.0
            }
        },
        nothing,
    );
    s.write("runs/ed_001.csv", &run_csv(&rows, &[("name", "ed"), ("baked_hash", "0000000000000000")]));
    assert_eq!(run(&strafing).view_yaw, None, "other inputs");
    s.write("runs/ed.preview.csv", &run_csv(&rows, &[("name", "ed"), ("baked_hash", &hash)]));
    let shown = run(&strafing);
    let cam = shown.view_yaw.unwrap();
    assert_eq!((shown.hash, *cam.keys().next().unwrap()), (hash, (11 - CAM_MARGIN).max(0) as usize));
    assert!((14..26).all(|t| (cam[&t] - 90.0).abs() < 0.1));
    assert!(bake("/api/preview", "ed.preview", &strafing).view_yaw.is_some());
    assert_eq!(bake("/api/record", "ed.record", &strafing).view_yaw, None);
    assert_eq!(run(&with(&strafing, json!({"camera_smoothing": "off"}))).view_yaw, None);
    let whole = run(&with(&strafing, json!({"camera_smoothing": "all"}))).view_yaw.unwrap();
    assert!(whole.keys().copied().eq(0..50) && (whole[&20] - 90.0).abs() < 0.1);
    s.beat(&format!("version 0.14.0\n{IDLE}"), 0);
    assert_eq!(run(&strafing).view_yaw, None);
}

/// A video isn't recorded with a camera that should be smooth and isn't.
#[test]
fn a_render_needs_the_smooth_cameras_run() {
    let s = Server::new();
    let ed = Editor::new(s.root.0.join("timelines"), Config { cstrike_dir: Some(s.root.0.join("cstrike").display().to_string()), spcomp: None }, Some(s.root.0.join("out")));
    s.beat(&format!("version 0.18.0\n{IDLE}"), 0);
    let whole = doc(); // smoothed all along unless it says otherwise
    let hash = s.done("/api/state", json!({"name": "ed", "doc": whole}))["hash"].as_str().unwrap().to_string();
    let render = |doc: &Value| ed.render("ed", doc, "render ed.mp4\ntail 0.5\nviewmodel 0").unwrap()["error"].clone();
    assert!(render(&whole).as_str().unwrap().contains("the smooth camera needs"));
    assert_eq!(render(&with(&whole, json!({"camera_smoothing": "strafe"}))), Value::Null, "nothing to smooth");
    s.remove("requests/request.txt");
    s.write("runs/ed.preview.csv", &run_csv(&simulate(50, |_| 90.0, nothing), &[("name", "ed"), ("baked_hash", &hash)]));
    assert_eq!(render(&whole), Value::Null);
    assert_eq!(read_baked(&s.read("baked/ed.tas")).unwrap().view_yaw.unwrap().len(), 50);
}

#[test]
fn an_older_plugin_is_told_to_update() {
    let s = Server::new();
    let viewed = with(&doc(), json!({"view_pitch": {"keys": [[0, 2.0], [10, 18.25], [25, -12.5]]}}));
    s.beat(&format!("version 0.8.0\n{IDLE}"), 0);
    for path in ["/api/run", "/api/preview", "/api/record"] {
        s.fails(path, json!({"name": "ed", "doc": viewed, "at": 5}), "plugin is 0.8.0, which can't play a view pitch");
    }
    s.done("/api/preview", json!({"name": "ed", "doc": doc()})); // without one, 0.8 plays it
    s.remove("requests/request.txt");
    s.beat(&format!("version 0.9.0\n{IDLE}"), 0);
    s.done("/api/run", json!({"name": "ed", "doc": viewed}));
    assert_eq!(read_baked(&s.read("baked/ed.tas")).unwrap().view_pitch.unwrap()[10], 18.25);
    let state = |doc: Value| s.done("/api/state", json!({"name": "ed", "doc": doc}));
    let (plain, viewed) = (state(doc()), state(viewed));
    assert_eq!((&plain["preview"]["view_pitch"], &viewed["preview"]["view_pitch"][10]), (&json!(null), &json!(18.25)));
    assert_eq!(plain["hash"], viewed["hash"]);
}

#[test]
fn freezing_auto_strafe_plays_the_same_yaws() {
    let s = Server::new();
    let doc = with(&ops_doc(), json!({"strafe": [{"from": 40, "to": 70}]}));
    let freeze =
        |tick: i64| s.post("/api/op", json!({"name": "ed", "doc": doc, "edits": edits_of(&doc), "op": {"op": "freeze", "tick": tick}}));
    assert!(freeze(50)["error"].as_str().unwrap().contains("preview first"));
    // what the game played: the timeline's yaw, and its own aim on the auto-strafe ticks, through 180
    let old = inputs(&doc);
    let aim = |t: f64| f32(wrap_degrees(150.0 + 7.3 * (t - 40.0) + 0.001 * t * t));
    let played: Vec<f64> = old.iter().map(|t| if (40..70).contains(&t.tick) { aim(t.tick as f64) } else { f32(t.yaw) }).collect();
    let hash = s.done("/api/state", json!({"name": "ed", "doc": doc}))["hash"].as_str().unwrap().to_string();
    s.write("runs/ed.preview.csv", &run_csv(&simulate(120, |t| played[t as usize], nothing), &[("name", "ed"), ("baked_hash", &hash)]));
    let out = freeze(50);
    assert_eq!((&out["error"], &out["norm"]["strafe"]), (&json!(null), &json!([])));
    assert!(out["message"].as_str().unwrap().contains("froze ticks 40..69"));
    assert_eq!(inputs(&out["doc"]).iter().map(|t| f32(t.yaw)).collect::<Vec<_>>(), played);
    assert!(freeze(10)["error"].as_str().unwrap().contains("isn't auto-strafe"));
}

#[test]
fn recording_from_a_tick_asks_the_game_and_joins_what_it_recorded() {
    let s = Server::new();
    let doc = ops_doc();
    let id = s.done("/api/record", json!({"name": "ed", "doc": doc, "at": 60}))["id"].clone();
    assert_eq!(s.read("requests/request.txt"), format!("id {}\nload ed.record\nrecord 60\n", id.as_str().unwrap()));
    s.fails("/api/record", json!({"name": "ed", "doc": doc, "at": 0}), "between 1 and");

    let mut rec = inputs(&doc)[..60].to_vec();
    rec.extend((60..130).map(|tick| tasurf::bake::TickInput { tick, yaw: 1.5, pitch: 0.0, forwardmove: 0.0, sidemove: 0.0, buttons: 0 }));
    let mut lines =
        vec!["@format tasurf-baked 1".to_string(), "@name ed_from60".into(), "@map surf_test".into(), format!("@ticks {}", rec.len())];
    lines.extend(
        ["@start origin 0.000000 0.000000 0.000000", "@start angles 0.000000 90.000000 0.000000", tasurf::bake::COLUMNS].map(String::from),
    );
    lines.extend(rec.iter().map(|t| {
        let moves = [t.yaw, t.pitch, t.forwardmove, t.sidemove].map(f32r).join(",");
        format!("{},{moves},{}", t.tick, t.buttons)
    }));
    lines.insert(2, format!("@hash {}", content_hash(&lines)));
    s.write("baked/ed_from60.tas", &(lines.join("\n") + "\n"));
    let out = s.done(
        "/api/op",
        json!({"name": "ed", "doc": doc, "edits": edits_of(&doc), "op": {"op": "splice", "recording": "ed_from60", "at": 60}}),
    );
    assert!(out["message"].as_str().unwrap().contains("70 live tick(s), 130 in all (exact)"), "{}", out["message"]);
}

#[test]
fn a_map_change_and_the_in_game_path_are_requests_too() {
    let s = Server::new();
    let id = s.done("/api/changemap", json!({"map": "surf_test"}))["id"].clone();
    assert_eq!(s.read("requests/changemap.txt"), format!("id {}\nmap surf_test\n", id.as_str().unwrap()));
    for bad in [json!("../surf_test"), json!("a b"), json!(5), json!(null)] {
        s.fails("/api/changemap", json!({ "map": bad }), "bad map name");
    }
    let draw = |fields: Value| {
        s.done("/api/draw", with(&json!({"map": "surf_test"}), fields));
        s.read("requests/draw.txt").lines().map(String::from).collect::<Vec<_>>()
    };
    let first = draw(json!({"path": "ed.preview.csv", "ghost": "ed_003.csv", "timeline": "ed", "cursor": 120, "files": "3fa9c2"}));
    assert!(first[0].starts_with("id "));
    assert_eq!(first[1..], ["map surf_test", "path ed.preview.csv", "ghost ed_003.csv", "timeline ed", "cursor 120", "files 3fa9c2"]);
    let second = draw(json!({"path": "ed_004.csv", "ghost": null}));
    assert_ne!(second[0], first[0], "a new id makes the plugin draw again");
    assert_eq!(second[3..], ["ghost -", "timeline -", "cursor -", "files -"]);
    assert_eq!(draw(json!({"path": "a.csv", "box": false})).last().unwrap(), "box 0");
    s.fails("/api/draw", json!({"map": "surf_test", "path": "../x.csv"}), "bad name");
    s.fails("/api/draw", json!({"map": "surf_test", "path": "a.csv", "cursor": -3}), "bad cursor");
}

#[test]
fn the_games_status_is_its_heartbeats() {
    let s = Server::new();
    let detail = |ok: bool, why: &str| {
        let g = s.get("/api/game");
        assert!(g["ok"] == json!(ok) && g["detail"].as_str().unwrap().contains(why), "{g}");
        g
    };
    detail(false, "sm plugins reload tasurf");
    s.beat("version 0.4.1\nmap surf_test\nplayer spectator\nstate idle\ntime 0\n", 0);
    detail(false, "join a team");
    s.beat("version 0.4.1\nmap surf_test\nplayer alive\nstate idle\ntime 0\n", 0);
    let g = detail(true, "");
    assert_eq!([&g["version"], &g["map"]], ["0.4.1", "surf_test"]);
    s.beat("version 0.4.1\nmap surf_test\nplayer alive\nstate idle\ntime 0\n", 30);
    detail(false, "isn't responding");
    s.beat("version 0.6.0\nmap surf_test\nplayer alive\nmode record\nbot ready\nstate idle\nready no\nwhy you're in record mode: tas_mode edit\n", 0);
    let g = detail(false, "you're in record mode: tas_mode edit");
    assert_eq!([&g["mode"], &g["bot"]], ["record", "ready"]);
    s.beat("version 0.6.0\nmap surf_test\nplayer dead\nmode edit\nbot ready\nstate idle\nready yes\n", 0);
    detail(true, ""); // the bot plays: you don't need to be alive
}

#[test]
fn a_run_is_compared_and_drawn_small() {
    let s = Server::new();
    assert_eq!(s.get("/api/thumb?name=ed")["points"], json!(null));
    let mut rows = simulate(600, |_| 90.0, nothing);
    rows[400..].iter_mut().for_each(|r| r.pos[0] += 5000.0); // a teleport
    s.write("runs/ed_001.csv", &run_csv(&rows, &[("name", "ed")]));
    let thumb = s.get("/api/thumb?name=ed");
    let points = thumb["points"].as_array().unwrap();
    assert!(thumb["file"] == "ed_001.csv" && points.len() <= 242);
    assert_eq!(points.iter().filter(|p| p.is_null()).count(), 1);
    for (point, row) in [(&points[0], &rows[0]), (points.last().unwrap(), &rows[599])] {
        near(point[0].as_f64().unwrap(), row.pos[0], 0.051);
        near(point[1].as_f64().unwrap(), row.pos[1], 0.051);
    }
    let state = s.get("/api/open?name=ed");
    assert_eq!((&state["run"]["file"], state["run"]["kinds"].as_array().unwrap().len()), (&json!("ed_001.csv"), 600));
    assert_eq!(state["analysis"]["first_diff"], json!(0));
}

#[test]
fn the_start_screen_lists_and_creates() {
    let s = Server::new();
    let info = &s.get("/api/list")["info"][0];
    assert_eq!((&info["name"], &info["map"], &info["length"], &info["runs"]), (&json!("ed"), &json!("surf_test"), &json!(50), &json!(0)));
    let yaw = 89.12001037597656;
    let spot = json!({"format": "tasurf-start", "version": 1, "map": "surf_test", "origin": [1.0, 2.0, 3.0], "angles": [10.0, yaw, 0.0],
                      "angles_bits": ["41200000", "42B23D72", "00000000"], "on_ground": true});
    s.write("starts/spot.json", &spot.to_string());
    s.write("starts/broken.json", "{");
    let starts = s.get("/api/starts")["starts"].clone();
    assert_eq!((&starts[0]["name"], &starts[1]["name"], &starts[1]["yaw"]), (&json!("broken"), &json!("spot"), &json!(yaw)));
    assert!(starts[0]["error"].is_string());

    s.done("/api/create", json!({"name": "fresh", "start": "spot", "length": 120}));
    let fresh = s.saved("fresh");
    assert_eq!((&fresh["map"], &fresh["length"], &fresh["keys"]), (&json!("surf_test"), &json!(120), &json!([])));
    assert_eq!(fresh["yaw"]["keys"], json!([[0, yaw, "cubic"]]));
    assert!(fresh["start"].get("format").is_none(), "copied in");
    assert_eq!(bake_inputs(&parse(&fresh))[0].yaw, yaw);
    for (body, why) in [
        (json!({"name": "fresh", "start": "spot"}), "already exists"),
        (json!({"name": "a b", "start": "spot"}), "letters"),
        (json!({"name": "zero", "start": "spot", "length": 0}), "1 to"),
        (json!({"name": "nostart", "start": "nope"}), "No such file"),
    ] {
        s.fails("/api/create", body, why);
    }
    s.done("/api/create", json!({"name": "ed_copy", "copy": "ed"}));
    let copy = s.saved("ed_copy");
    assert_eq!((&copy["name"], &copy["_comment"]), (&json!("ed_copy"), &json!("keep me")));
    assert_eq!(s.get("/api/list")["timelines"], json!(["ed", "ed_copy", "fresh"]));
}
