//! The plugin's sources agree with the back end and the page on files, names and numbers (no test runs the plugin).

mod common;

use common::*;
use serde_json::json;
use tasurf::bake::{bake_inputs, read_baked, render_baked, FNV_OFFSET, FNV_PRIME, VIEW_PITCH_PER_LINE};
use tasurf::camera::{CAM_BREAK, CAM_HALF, CAM_MARGIN, VIEW_YAW_PER_LINE};
use tasurf::timeline::load_timeline;
use tasurf_movement::player::{AIR_SPEED_CAP, DUCK_SPEED};

#[track_caller]
fn says(file: &str, lines: &[&str]) {
    let source = plugin(file);
    for line in lines {
        assert!(source.contains(line), "{file} doesn't say: {line}");
    }
}

/// What follows `before` in the text, up to `end`.
fn after<'a>(text: &'a str, before: &str, end: char) -> &'a str {
    let at = text.find(before).unwrap_or_else(|| panic!("no {before}")) + before.len();
    text[at..].split(end).next().unwrap().trim()
}

#[test]
fn run_csvs_have_the_columns_read_here() {
    says("tasurf/record.sp", &[&format!("#define CSV_COLUMNS \"{COLUMNS}\"")]);
    let recorder = plugin("tasurf/recorder.sp");
    assert!(recorder.contains("\"tick,yaw,pitch,forwardmove,sidemove,buttons,yaw_bits,pitch_bits,forwardmove_bits,sidemove_bits\""));
    assert!(recorder.contains("\"fnv1a32:%08x\""));
    let number = |name: &str| after(&recorder, &format!("#define {name}"), '\n').split(' ').next().unwrap().parse::<i64>().unwrap();
    assert_eq!((number("FNV_INIT") as u32, number("FNV_PRIME") as u32), (FNV_OFFSET, FNV_PRIME));
}

/// Exactly the shape Start_WriteJson (start.sp) writes, with -0.000000, as captured in the air.
const START: &str = r#"{
  "format": "tasurf-start", "version": 1, "map": "surf_test",
  "origin": [-63.968750, 3615.968750, 1200.031250], "origin_bits": ["C27FE000", "4561FF80", "44960100"],
  "angles": [4.312500, 179.428711, 0.000000], "angles_bits": ["408A0000", "43336DC0", "00000000"],
  "velocity": [812.250000, -0.000000, -152.500000], "velocity_bits": ["444B1000", "80000000", "C3188000"],
  "base_velocity": [0.000000, 0.000000, 0.000000], "base_velocity_flag": false, "on_ground": false, "ground_entity": 0,
  "ducked": false, "view_offset_z": 64.000000, "gravity": 0.000000, "lagged_movement": 1.000000,
  "velocity_modifier": 1.000000, "stamina": 0.000000, "health": 100, "maxspeed": 250.000000
}"#;

#[test]
fn a_start_the_plugin_wrote_bakes_exactly_and_it_reads_every_key() {
    let tmp = Temp::new();
    tmp.write("cap.json", START);
    let doc = json!({"format": "tasurf-timeline", "version": 1, "name": "c", "map": "surf_test", "length": 3,
                     "start": "cap", "yaw": {"keys": [[0, 179.428711]]}});
    let tl = load_timeline(&tmp.write("c.json", doc.to_string()), &[]).unwrap();
    let read = read_baked(&render_baked(&tl, &bake_inputs(&tl))).unwrap();
    for (key, want) in [
        ("origin_bits", "C27FE000 4561FF80 44960100"),
        ("velocity_bits", "444B1000 80000000 C3188000"),
        ("on_ground", "no"),
        ("gravity", "0.000000"),
        ("health", "100"),
        ("maxspeed", "250.000000"),
    ] {
        assert_eq!(read.start_get(key).unwrap().join(" "), want, "{key}");
    }
    assert!(read.inputs.iter().all(|t| t.pitch == 4.3125));
    for (key, _) in &read.start {
        says("tasurf/baked.sp", &[&format!("StrEqual(parts[1], \"{key}\")")]);
    }
}

#[test]
fn the_plugin_reads_what_the_baker_writes() {
    says(
        "tasurf/baked.sp",
        &[
            "StrEqual(parts[0], \"@strafe\") && ((n == 4 && version >= 2) || (n == 5 && version >= 3) || (n == 6 && version >= 5))",
            "StrEqual(parts[0], \"@autobhop\") && n == 1 && version >= 4",
            "strncmp(line, \"@view_pitch \", 12) == 0",
            "strncmp(line, \"@view_yaw \", 10) == 0",
            &format!("#define VIEW_PITCH_PER_LINE {VIEW_PITCH_PER_LINE} "),
            &format!("#define VIEW_YAW_PER_LINE {VIEW_YAW_PER_LINE}"),
            "char viewParts[VIEW_PITCH_PER_LINE + 3][", // the tag, the tick, and one more to notice too many
        ],
    );
    says(
        "tasurf.sp",
        &[
            "if (g_AutoBhop && AutoBhop_Apply(client, buttons))",
            "g_LastButtons = buttons;",
            // what replays show, but not while recording; the movement keeps the command's yaw
            "float camYaw = ti.hasViewYaw && !g_Recording ? ti.viewYaw : angles[1];",
            "view[1] = camYaw;",
            "\"m_angEyeAngles[0]\"",
            "FallDamage_OnClientPutInServer(client);",
        ],
    );
    says("tasurf/falldamage.sp", &["CreateConVar(\"tas_fall_damage\", \"0\"", "if ((damagetype & DMG_FALL) && !g_cvFallDamage.BoolValue)"]);
    says("tasurf/settings.sp", &["\"tas_fall_damage\""]);
    says("tasurf/autobhop.sp", &["CreateConVar(\"tas_autobhop\", \"1\""]);
    let page = std::fs::read_to_string(repo().join("tasurf/editor_static/index.html")).unwrap();
    let camera = format!("const CAM = {{ half: {CAM_HALF}, margin: {CAM_MARGIN}, break: {CAM_BREAK} }};");
    assert!(page.contains(&camera), "the page smooths the camera another way");
}

#[test]
fn auto_strafe_reads_the_games_settings() {
    let cvars = ["sv_airaccelerate", "sv_accelerate", "sv_friction", "sv_stopspeed", "sv_maxspeed"].map(|c| format!("\"{c}\""));
    says("tasurf/strafe.sp", &cvars.each_ref().map(String::as_str));
    says(
        "tasurf/strafe.sp",
        &[
            &format!("#define AIR_SPEED_CAP {AIR_SPEED_CAP:.1}"),
            &format!("#define DUCK_SPEED_MULTIPLIER {DUCK_SPEED}"),
            "(g_LastButtons & IN_JUMP)", // the buttons played: auto bhop lets jump go in the air
            "ti.strafeSwing > 0.0 && g_LastSidemove != 0.0",
        ],
    );
}

#[test]
fn requests_and_answers_have_the_lines_written_here() {
    says(
        "tasurf/remote.sp",
        &[
            "\"%s/requests/request.txt\"",
            "strncmp(line, \"id \", 3)",
            "strncmp(line, \"load \", 5)",
            "StrEqual(line, \"run\")",
            "StrEqual(line, \"preview\")",
            "strncmp(line, \"record \", 7)",
            "\"%s/requests/%s.result\"",
            "\"status %s\"",
            "\"csv %s\"",
            "\"detail %s\"",
            "\"baked %s\"", // the heartbeat:
            "\"ready %s\"",
            "\"why %s\"",
            "\"mode %s\"",
            "\"bot %s\"",
            "\"state idle\"",
            "\"version %s\"",
            "\"map %s\"", // the path in game:
            "\"%s/requests/draw.txt\"",
            "strncmp(line, \"map \", 4)",
            "strncmp(line, \"path \", 5)",
            "strncmp(line, \"ghost \", 6)",
            "strncmp(line, \"timeline \", 9)",
            "strncmp(line, \"cursor \", 7)",
            "strncmp(line, \"files \", 6)",
            "strncmp(line, \"box \", 4)",
            "\"%s/requests/changemap.txt\"",
            "IsMapValid(map)",
            "ForceChangeLevel(map,",
        ],
    );
    let remote = plugin("tasurf/remote.sp");
    let at = |text: &str| remote.find(text).unwrap();
    assert!(at("if (Remote_CheckChangeMap(target))") < at("\"%s/requests/request.txt\""), "a run waits for the new map");
    says("tasurf/preview.sp", &["\"%s/runs/%s.preview.csv\"", "\"superseded\""]);
}

/// Each of the replay bot's patches changes a byte its signature leaves open (2A, SourceMod's wildcard), so the plugin
/// finds the place again whether or not it's patched already.
#[test]
fn the_replay_bots_patches_are_found_again() {
    let source = plugin("tasurf/botmove.sp");
    for (i, name) in ["BotJump", "BotSolidMask"].iter().enumerate() {
        assert_eq!(after(&source, &format!("g_BotMove[{i}].name = \""), '"'), *name);
        let offset: usize = after(&source, &format!("g_BotMove[{i}].offset = "), ';').parse().unwrap();
        let signature = after(&source, &format!("BotMove_WriteSignature(f, g_BotMove[{i}].name, \""), '"');
        assert_eq!(signature.split(' ').nth(offset), Some("2A"), "{name}");
    }
}

/// The gamedata file the plugin writes is one SourceMod reads: each line holds one name, one brace or one "key" "value"
/// pair. (With a brace after a pair on the same line, SourceMod refused the file and the plugin didn't load.)
#[test]
fn the_plugins_gamedata_has_one_thing_per_line() {
    let source = plugin("tasurf/botmove.sp");
    let lines: Vec<&str> = source.lines().filter_map(|l| l.trim().strip_prefix("f.WriteLine(\"")).collect();
    assert!(lines.len() > 20);
    for line in lines {
        let mut text = String::new(); // the string as written, up to its closing quote
        let mut chars = line.chars();
        while let Some(c) = chars.next() {
            match c {
                '\\' => text.extend(chars.next()),
                '"' => break,
                _ => text.push(c),
            }
        }
        let names = text.matches('"').count() / 2;
        assert!(
            text.starts_with("//") || text == "{" || text == "}" || (!text.contains(['{', '}']) && (names == 1 || names == 2)),
            "{text}"
        );
    }
}
