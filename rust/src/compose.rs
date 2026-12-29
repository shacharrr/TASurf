//! The overlays on a rendered video (render.rs calls this once SVR has finished the movie): keys, speed graph, mini map,
//! timer and stage text. The page draws them, with the same code as its preview (tasurf/editor_static/overlay.js), and
//! sends each frame here as plain rgba; FFmpeg lays them over SVR's movie and encodes the video as the settings say.
//!
//! FFmpeg is its program (ffmpeg.exe): SVR brings only the libraries. If anything goes wrong on the way, the movie is
//! kept as SVR made it, without the overlays, and the page says why.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::{Map, Value};

/// No frame from the page for this long: it was closed.
const PATIENCE: Duration = Duration::from_secs(60);

fn quiet(program: &Path) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // no console window
    }
    c
}

/// ffmpeg.exe: the one set in tasurf.local.json ("ffmpeg"), on the PATH, or where installers put it (an app started
/// before the install doesn't have it on its PATH yet).
pub fn ffmpeg(set: Option<&str>) -> Option<PathBuf> {
    let exe = if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" };
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    let env = |k: &str| std::env::var_os(k).map(PathBuf::from);
    if let Some(d) = env("LOCALAPPDATA") {
        let winget = d.join("Microsoft").join("WinGet");
        dirs.push(winget.join("Links"));
        // where it can't make links, it leaves the program in its package's folder: Gyan.FFmpeg_…/ffmpeg-…/bin
        let inside = |p: PathBuf| std::fs::read_dir(p).into_iter().flatten().flatten().map(|e| e.path());
        for p in inside(winget.join("Packages")).filter(|p| p.file_name().map_or(false, |n| n.to_string_lossy().contains("FFmpeg"))) {
            dirs.extend(inside(p).map(|v| v.join("bin")));
        }
    }
    if let Some(d) = env("USERPROFILE") {
        dirs.push(d.join("scoop").join("shims"));
    }
    if let Some(d) = env("ProgramData") {
        dirs.push(d.join("chocolatey").join("bin"));
    }
    dirs.push(crate::config::repo_root().join("third_party").join("ffmpeg"));
    dirs.push(crate::config::repo_root().join("third_party").join("ffmpeg").join("bin"));
    set.map(PathBuf::from).into_iter().chain(dirs.into_iter().filter(|d| d.is_absolute()).map(|d| d.join(exe))).find(|p| p.is_file())
}

/// A movie's size and length, from what `ffmpeg -i` says about it.
#[derive(Debug, PartialEq, Clone, Copy)]
pub struct Movie {
    pub width: u32,
    pub height: u32,
    pub seconds: f64,
}

fn read_probe(text: &str) -> Option<Movie> {
    let time = text.split("Duration: ").nth(1)?.split(',').next()?.trim();
    let mut seconds = 0.0;
    for part in time.split(':') {
        seconds = seconds * 60.0 + part.parse::<f64>().ok()?;
    }
    let video = text.lines().find(|l| l.contains("Stream #") && l.contains("Video: "))?;
    let (width, height) = video.split([',', ' ']).find_map(|w| {
        let (a, b) = w.split_once('x')?;
        Some((a.parse::<u32>().ok().filter(|n| *n >= 16)?, b.parse::<u32>().ok().filter(|n| *n >= 16)?))
    })?;
    Some(Movie { width, height, seconds })
}

pub fn probe(ffmpeg: &Path, movie: &Path) -> Result<Movie, String> {
    let out = quiet(ffmpeg).args(["-hide_banner", "-i"]).arg(movie).stdin(Stdio::null()).output().map_err(|e| format!("couldn't start FFmpeg: {}", e))?;
    read_probe(&String::from_utf8_lossy(&out.stderr)).ok_or_else(|| "FFmpeg couldn't read SVR's movie".into())
}

/// FFmpeg's arguments: SVR's movie, the overlays over it, encoded as the settings say; the sound as it is.
fn arguments(s: &Map<String, Value>, movie: &Path, m: Movie, dest: &Path) -> Vec<String> {
    let text = |k: &str| s.get(k).map_or(String::new(), |v| v.as_str().map_or_else(|| v.to_string(), str::to_string));
    let dnxhr = text("encoder") == "dnxhr";
    let (format, pixels) = if dnxhr { ("yuv422", "yuv422p") } else if text("encoder") == "libx264_444" { ("yuv444", "yuv444p") } else { ("yuv420", "yuv420p") };
    let mut a: Vec<String> = ["-hide_banner", "-loglevel", "error", "-nostdin", "-y", "-i"].iter().map(|x| x.to_string()).collect();
    a.push(movie.display().to_string());
    a.extend(["-f", "rawvideo", "-pixel_format", "rgba", "-video_size"].iter().map(|x| x.to_string()));
    a.push(format!("{}x{}", m.width, m.height));
    a.extend(["-framerate".into(), text("fps"), "-i".into(), "pipe:0".into(), "-filter_complex".into()]);
    // (the overlays' last frame stays if the movie is a frame longer)
    a.push(format!("[1:v]scale=out_color_matrix=bt709:out_range=tv,format=yuva444p[o];[0:v][o]overlay=format={}:eof_action=repeat,format={}[v]", format, pixels));
    a.extend(["-map", "[v]", "-map", "0:a?", "-c:a", "copy"].iter().map(|x| x.to_string()));
    if dnxhr {
        a.extend(["-c:v".into(), "dnxhd".into(), "-profile:v".into(), format!("dnxhr_{}", text("dnxhr_profile"))]);
    } else {
        a.extend(["-c:v".into(), "libx264".into(), "-preset".into(), text("preset"), "-crf".into(), text("crf")]);
        if s.get("intra").and_then(Value::as_bool) == Some(true) {
            a.extend(["-g".into(), "1".into()]);
        }
    }
    if text("container") != "mkv" {
        a.extend(["-movflags".into(), "+faststart".into()]);
    }
    a.push(dest.display().to_string());
    a
}

struct Work {
    id: String,
    child: Child,
    stdin: Option<ChildStdin>, // None: a frame is being written, or they're all in
    size: usize,
    last: Instant,
    frames: u64,
    error: Option<String>,
}

static WORK: Mutex<Option<Work>> = Mutex::new(None);

fn with<T>(f: impl FnOnce(&mut Option<Work>) -> T) -> T {
    f(&mut WORK.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Start FFmpeg on a movie; the page's frames follow (frame, then finish), and wait() sees it through.
pub fn start(ffmpeg: &Path, id: &str, s: &Map<String, Value>, movie: &Path, m: Movie, dest: &Path) -> Result<(), String> {
    let log = std::fs::File::create(dest.with_extension("log")).map_err(|e| e.to_string())?;
    let mut child = quiet(ffmpeg)
        .args(arguments(s, movie, m, dest))
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(log)
        .spawn()
        .map_err(|e| format!("couldn't start FFmpeg: {}", e))?;
    let stdin = child.stdin.take();
    let size = m.width as usize * m.height as usize * 4;
    with(|w| *w = Some(Work { id: id.into(), child, stdin, size, last: Instant::now(), frames: 0, error: None }));
    Ok(())
}

/// A frame as overlay.js packs it: words of 32 bits (little endian), n and the pixel n repeat, or n with its top bit set
/// and n pixels as they are. None if it isn't `size` bytes of pixels.
fn unpack(packed: &[u8], size: usize) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(size);
    let mut at = 0;
    while at < packed.len() {
        let n = u32::from_le_bytes(packed.get(at..at + 4)?.try_into().ok()?);
        let bytes = (n & 0x7fff_ffff) as usize * 4;
        at += 4;
        if bytes > size - out.len() {
            return None;
        }
        if n >> 31 == 1 {
            out.extend_from_slice(packed.get(at..at + bytes)?);
            at += bytes;
        } else {
            let pixel = packed.get(at..at + 4)?;
            at += 4;
            for _ in 0..bytes / 4 {
                out.extend_from_slice(pixel);
            }
        }
    }
    (out.len() == size).then_some(out)
}

/// The page's next frame, packed.
pub fn frame(id: &str, packed: &[u8]) -> Result<(), String> {
    let size = with(|w| w.as_ref().filter(|w| w.id == id).map(|w| w.size)).ok_or("no video is waiting for overlays")?;
    let rgba = unpack(packed, size).ok_or("a frame that isn't the video's size")?;
    // the pipe is taken out while it's written to, so a stuck FFmpeg can still be stopped by wait()
    let mut pipe = with(|w| {
        let w = w.as_mut().filter(|w| w.id == id).ok_or("no video is waiting for overlays")?;
        w.last = Instant::now();
        w.stdin.take().ok_or_else(|| "FFmpeg isn't taking frames".to_string())
    })?;
    let written = pipe.write_all(&rgba);
    with(|w| {
        if let Some(w) = w.as_mut().filter(|w| w.id == id) {
            w.last = Instant::now();
            w.frames += 1;
            if written.is_ok() {
                w.stdin = Some(pipe);
            }
        }
    });
    written.map_err(|e| format!("FFmpeg stopped: {}", e))
}

/// The page has sent every frame, or couldn't (error).
pub fn finish(id: &str, error: Option<&str>) -> Result<(), String> {
    with(|w| {
        let w = w.as_mut().filter(|w| w.id == id).ok_or("no video is waiting for overlays")?;
        w.stdin = None; // the pipe's end: FFmpeg finishes the file
        w.last = Instant::now();
        w.error = error.map(str::to_string);
        Ok(())
    })
}

pub fn frames_done() -> u64 {
    with(|w| w.as_ref().map_or(0, |w| w.frames))
}

/// Until FFmpeg has finished the video, or why it didn't.
pub fn wait(dest: &Path) -> Result<(), String> {
    let log = dest.with_extension("log");
    let result = loop {
        let step = with(|w| {
            let w = match w.as_mut() {
                Some(w) => w,
                None => return Some(Err("it was stopped".to_string())),
            };
            if let Some(e) = w.error.take() {
                return Some(Err(e));
            }
            match w.child.try_wait() {
                Ok(Some(st)) if st.success() && w.frames > 0 => Some(Ok(())),
                Ok(Some(_)) => {
                    let said = std::fs::read_to_string(&log).unwrap_or_default();
                    Some(Err(format!("FFmpeg failed: {}", said.lines().last().unwrap_or("it didn't say why"))))
                }
                Ok(None) if w.stdin.is_some() && w.last.elapsed() > PATIENCE => Some(Err("the page stopped drawing them (was it closed?)".into())),
                Ok(None) if w.last.elapsed() > PATIENCE * 20 => Some(Err("FFmpeg didn't finish".into())),
                Ok(None) => None,
                Err(e) => Some(Err(e.to_string())),
            }
        });
        if let Some(r) = step {
            break r;
        }
        std::thread::sleep(Duration::from_millis(200));
    };
    with(|w| {
        if let Some(mut w) = w.take() {
            let _ = w.child.kill(); // nothing when it has ended
            let _ = w.child.wait();
        }
    });
    let _ = std::fs::remove_file(&log);
    if result.is_err() {
        let _ = std::fs::remove_file(dest);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_what_ffmpeg_says() {
        let t = "Input #0, mov,mp4, from 'a 64x64 b.mp4':\n  Duration: 00:01:09.50, start: 0.000000, bitrate: 4177 kb/s\n  Stream #0:0[0x1](und): \
                 Video: h264 (High) (avc1 / 0x31637661), yuv420p(tv, bt709, progressive), 2560x1440 [SAR 1:1 DAR 16:9], 4174 kb/s, 60 fps, 60 tbr\n";
        assert_eq!(read_probe(t), Some(Movie { width: 2560, height: 1440, seconds: 69.5 }));
        assert_eq!(read_probe("a.mp4: Invalid data found"), None);
    }

    #[test]
    fn unpacks_what_the_page_packs() {
        // tests/overlay.test.js packs the same pixels into the same bytes
        let packed = [4, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0x80, 1, 2, 3, 4, 5, 6, 7, 8, 3, 0, 0, 0, 9, 9, 9, 9];
        let pixels: Vec<u8> = [[0; 4], [0; 4], [0; 4], [0; 4], [1, 2, 3, 4], [5, 6, 7, 8], [9; 4], [9; 4], [9; 4]].concat();
        assert_eq!(unpack(&packed, 36).unwrap(), pixels);
        for (p, n) in [(&packed[..], 32), (&packed[..], 40), (&packed[..18], 36), (&packed[..10], 16), (&[255u8; 8][..], 36)] {
            assert!(unpack(p, n).is_none());
        }
    }

    /// A real FFmpeg, where there is one: overlays cover the picture where they're drawn and nowhere else; a page that
    /// gives up leaves no file.
    #[test]
    fn lays_frames_over_a_movie() {
        let Some(ff) = ffmpeg(None) else { return eprintln!("skipped: no ffmpeg") };
        let d = std::env::temp_dir().join(format!("tasurf_compose_{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let (movie, dest) = (d.join("in.mp4"), d.join("out.mp4"));
        let made = Command::new(&ff).args(["-loglevel", "error", "-y", "-f", "lavfi", "-i", "color=blue:s=64x48:r=30:d=0.5", "-pix_fmt", "yuv420p"]).arg(&movie).status();
        assert!(made.unwrap().success());
        let m = probe(&ff, &movie).unwrap();
        assert_eq!((m.width, m.height, m.seconds), (64, 48, 0.5));
        let mut s = crate::render::defaults();
        s.insert("fps".into(), json!(30));
        start(&ff, "a", &s, &movie, m, &dest).unwrap();
        // the left half red, the right half clear
        let rgba: Vec<u8> = (0..96).flat_map(|i| [32, 0, 0, 0].into_iter().chain(if i % 2 == 0 { [255, 0, 0, 255] } else { [0, 0, 0, 0] })).collect();
        assert!(frame("b", &rgba).is_err() && frame("a", &rgba[8..]).is_err());
        for _ in 0..15 {
            frame("a", &rgba).unwrap();
        }
        finish("a", None).unwrap();
        wait(&dest).unwrap();
        let raw = Command::new(&ff).args(["-loglevel", "error", "-i"]).arg(&dest).args(["-f", "rawvideo", "-pix_fmt", "rgb24", "-"]).output().unwrap().stdout;
        assert_eq!(raw.len(), 15 * 64 * 48 * 3);
        let at = |x: usize| &raw[(14 * 64 * 48 + 24 * 64 + x) * 3..][..3];
        assert!(at(10)[0] > 200 && at(10)[2] < 60, "{:?}", at(10));
        assert!(at(54)[2] > 200 && at(54)[0] < 60, "{:?}", at(54));

        start(&ff, "c", &s, &movie, m, &dest).unwrap();
        frame("c", &rgba).unwrap();
        finish("c", Some("the page broke")).unwrap();
        assert_eq!(wait(&dest).unwrap_err(), "the page broke");
        assert!(!dest.exists() && !dest.with_extension("log").exists());
        let _ = std::fs::remove_dir_all(&d);
    }
}
