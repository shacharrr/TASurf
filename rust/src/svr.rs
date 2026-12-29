//! Is SVR installed and the newest? If not, the page offers to install it, and only does after a yes. (And the terminal
//! that installs FFmpeg, which the overlays need: compose.rs.)
//!
//! SVR hooks into the game, so a game update can break it until its author releases the next version. Its version is a
//! number, what svr_dll_version in svr_game64.dll returns; it's read from the file, without running it. The newest one's
//! number comes from where GitHub sends the download of the latest release to. Offline, the newest isn't known, and
//! whatever is installed is used.
//!
//! It's installed in a folder of its own, third_party/svr-<version> in TASurf's folder, which then becomes the one in use.
//! An SVR you put somewhere yourself is never changed.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::config::repo_root;

/// Also what SVR's own update.cmd downloads.
const ZIP: &str = "https://github.com/crashfort/SourceDemoRender/releases/latest/download/svr.zip";
const LOOK_AGAIN: Duration = Duration::from_secs(600); // when GitHub couldn't be reached

/// A program of Windows' own (curl.exe and tar.exe come with Windows 10): not another of that name on the PATH.
fn windows_program(name: &str) -> Command {
    let own = std::env::var_os("SystemRoot").map(|r| PathBuf::from(r).join("System32").join(format!("{}.exe", name))).filter(|p| p.is_file());
    #[allow(unused_mut)]
    let mut c = own.map_or_else(|| Command::new(name), Command::new);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // no console window
    }
    c
}

// ---------------------------------------------------------------- versions

/// What an exported function that only returns a number returns (mov eax, n; ret): a 64-bit DLL's bytes.
fn exported_number(b: &[u8], name: &str) -> Option<u32> {
    let u16_at = |o: usize| Some(u16::from_le_bytes(b.get(o..o.checked_add(2)?)?.try_into().ok()?) as usize);
    let u32_at = |o: usize| Some(u32::from_le_bytes(b.get(o..o.checked_add(4)?)?.try_into().ok()?) as usize);
    let pe = u32_at(0x3c)?;
    if b.get(pe..pe + 4)? != b"PE\0\0" || u16_at(pe + 24)? != 0x20b {
        return None;
    }
    let sections = pe + 24 + u16_at(pe + 20)?;
    let count = u16_at(pe + 6)?;
    // an address in memory, as where it is in the file
    let file = |rva: usize| {
        (0..count).find_map(|i| {
            let s = sections + 40 * i;
            let (at, size, raw) = (u32_at(s + 12)?, u32_at(s + 16)?, u32_at(s + 20)?);
            (at <= rva && rva < at + size).then(|| rva - at + raw)
        })
    };
    let exports = file(u32_at(pe + 24 + 112)?)?;
    let (functions, names, ordinals) = (file(u32_at(exports + 28)?)?, file(u32_at(exports + 32)?)?, file(u32_at(exports + 36)?)?);
    for i in 0..u32_at(exports + 24)?.min(4096) {
        let n = file(u32_at(names + 4 * i)?)?;
        if b.get(n..n + name.len() + 1)?.strip_suffix(&[0]) == Some(name.as_bytes()) {
            let code = file(u32_at(functions + 4 * u16_at(ordinals + 2 * i)?)?)?;
            return (b.get(code) == Some(&0xb8) && b.get(code + 5) == Some(&0xc3)).then(|| u32_at(code + 1))?.map(|v| v as u32);
        }
    }
    None
}

/// The version of the SVR in a folder; None if it doesn't say.
pub fn version(dir: &Path) -> Option<u32> {
    exported_number(&std::fs::read(dir.join("svr_game64.dll")).ok()?, "svr_dll_version").filter(|v| (1..10000).contains(v))
}

/// The version in where the latest release's download leads: .../releases/download/49/svr.zip.
fn release_in(headers: &str) -> Option<u32> {
    let to = headers.lines().filter_map(|l| l.split_once(':')).find(|(k, _)| k.trim().eq_ignore_ascii_case("location"))?.1.trim();
    to.split_once("/releases/download/")?.1.split_once('/')?.0.trim_start_matches('v').parse().ok()
}

#[derive(Clone, Copy)]
enum Newest {
    Looking,
    Is(u32),
    Unknown(Instant),
}

/// The newest SVR's version, once GitHub has said (asked in the background, so nothing waits for it).
pub fn newest() -> Option<u32> {
    static NEWEST: Mutex<Option<Newest>> = Mutex::new(None);
    let mut g = NEWEST.lock().unwrap_or_else(|e| e.into_inner());
    match *g {
        Some(Newest::Is(v)) => return Some(v),
        Some(Newest::Looking) => return None,
        Some(Newest::Unknown(at)) if at.elapsed() < LOOK_AGAIN => return None,
        _ => *g = Some(Newest::Looking),
    }
    std::thread::spawn(|| {
        let out = windows_program("curl").args(["--silent", "--head", "--max-time", "10", ZIP]).stdin(Stdio::null()).output();
        let found = out.ok().and_then(|o| release_in(&String::from_utf8_lossy(&o.stdout)));
        *NEWEST.lock().unwrap_or_else(|e| e.into_inner()) = Some(found.map_or(Newest::Unknown(Instant::now()), Newest::Is));
    });
    None
}

/// "missing", "incomplete" (files of it are gone), "outdated" or "ok" (also when the versions aren't known).
pub fn state(dir: Option<&Path>, complete: bool, have: Option<u32>, newest: Option<u32>) -> &'static str {
    match (dir, have, newest) {
        (None, ..) => "missing",
        _ if !complete => "incomplete",
        (_, Some(h), Some(n)) if h < n => "outdated",
        _ => "ok",
    }
}

// ---------------------------------------------------------------- installing it

#[derive(Clone, Default)]
struct Install {
    state: &'static str, // "", "downloading", "extracting", "done", "failed"
    error: Option<String>,
}

static INSTALL: Mutex<Install> = Mutex::new(Install { state: "", error: None });

fn set(state: &'static str, error: Option<String>) {
    *INSTALL.lock().unwrap_or_else(|e| e.into_inner()) = Install { state, error };
}

fn part() -> PathBuf {
    repo_root().join("third_party").join("svr-download")
}

pub fn installing() -> bool {
    ["downloading", "extracting"].contains(&INSTALL.lock().unwrap_or_else(|e| e.into_inner()).state)
}

pub fn install_state() -> Value {
    let i = INSTALL.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let bytes = if i.state == "downloading" { std::fs::metadata(part().join("svr.zip")).map_or(0, |m| m.len()) } else { 0 };
    json!({"state": i.state, "error": i.error, "bytes": bytes})
}

/// Download the newest SVR and use it from now on (in the background: install_state says how it goes).
/// use_it: makes the folder the one TASurf uses.
pub fn install(use_it: fn(&Path) -> Result<(), String>) -> Result<(), String> {
    {
        let mut i = INSTALL.lock().unwrap_or_else(|e| e.into_inner());
        if ["downloading", "extracting"].contains(&i.state) {
            return Ok(());
        }
        *i = Install { state: "downloading", error: None };
    }
    std::thread::spawn(move || {
        let r = fetch(&part(), &repo_root().join("third_party")).and_then(|dir| use_it(&dir));
        let _ = std::fs::remove_dir_all(part());
        match r {
            Ok(()) => set("done", None),
            Err(e) => set("failed", Some(e)),
        }
    });
    Ok(())
}

/// The newest SVR into `into`/svr-<version>, by way of the folder `tmp`.
fn fetch(tmp: &Path, into: &Path) -> Result<PathBuf, String> {
    let _ = std::fs::remove_dir_all(tmp);
    std::fs::create_dir_all(tmp).map_err(|e| format!("couldn't make {}: {}", tmp.display(), e))?;
    let zip = tmp.join("svr.zip");
    let run = |c: &mut Command, what: &str| -> Result<(), String> {
        let o = c.stdin(Stdio::null()).output().map_err(|e| format!("{}: {}", what, e))?;
        let why = String::from_utf8_lossy(&o.stderr).trim().to_string();
        if o.status.success() { Ok(()) } else { Err(format!("{}: {}", what, if why.is_empty() { o.status.to_string() } else { why })) }
    };
    // given up on when nothing has come for half a minute
    run(windows_program("curl").args(["--fail", "--location", "--silent", "--show-error", "--proto", "=https", "--connect-timeout", "15",
        "--speed-limit", "1", "--speed-time", "30", "--output"]).arg(&zip).arg(ZIP), "couldn't download SVR")?;
    set("extracting", None);
    // Windows' tar reads zip files; elsewhere (only the tests) unzip does
    if cfg!(windows) {
        run(windows_program("tar").arg("-xf").arg(&zip).arg("-C").arg(tmp), "couldn't extract SVR")?;
    } else {
        run(Command::new("unzip").arg("-q").arg(&zip).arg("-d").arg(tmp), "couldn't extract SVR")?;
    }
    let new = tmp.join("svr"); // as its zip has it
    let gone = "if you have an antivirus, see whether it took a file away (Windows Security: Protection history)";
    if !new.join("svr_launcher64.exe").is_file() {
        return Err(format!("the download isn't the SVR this TASurf knows, or a file of it is missing: {}", gone));
    }
    let missing = crate::launch::svr_missing_libraries(&new);
    if !missing.is_empty() {
        return Err(format!("{} missing from the download: {}", missing.join(", "), gone));
    }
    let name = version(&new).map_or("svr-new".to_string(), |v| format!("svr-{}", v));
    // a folder of that name that's there already (this one broke, or its game still runs) stays as it is
    let dir = (1..).map(|i| into.join(if i == 1 { name.clone() } else { format!("{}_{}", name, i) })).find(|d| !d.exists()).unwrap_or_default();
    std::fs::rename(&new, &dir).map_err(|e| format!("couldn't put SVR in {}: {}", dir.display(), e))?;
    Ok(dir)
}

/// A terminal that installs FFmpeg with winget, Windows' own installer: you see it, and answer what it asks.
pub fn ffmpeg_terminal() -> Result<(), String> {
    if !cfg!(windows) {
        return Err("only on Windows: install FFmpeg yourself here".into());
    }
    let mut c = Command::new("cmd");
    c.args(["/K", "winget", "install", "--exact", "--id", "Gyan.FFmpeg"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0000_0010); // CREATE_NEW_CONSOLE
    }
    c.spawn().map(|_| ()).map_err(|e| format!("couldn't open a terminal: {}", e))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A DLL cut down to what's read: one section, with exports that return numbers.
    fn dll(names: &[(&str, u32)]) -> Vec<u8> {
        let mut b = vec![0u8; 0x400];
        let put = |b: &mut Vec<u8>, at: usize, v: u32| b[at..at + 4].copy_from_slice(&v.to_le_bytes());
        put(&mut b, 0x3c, 0x40);
        b[0x40..0x44].copy_from_slice(b"PE\0\0");
        b[0x46] = 1; // sections
        b[0x54] = 0xf0; // the optional header's size
        b[0x58..0x5a].copy_from_slice(&[0x0b, 0x02]);
        put(&mut b, 0x58 + 112, 0x1000);
        let s = 0x58 + 0xf0;
        put(&mut b, s + 12, 0x1000);
        put(&mut b, s + 16, 0x200);
        put(&mut b, s + 20, 0x200);
        put(&mut b, 0x200 + 24, names.len() as u32);
        for (o, v) in [(28, 0x1040), (32, 0x1060), (36, 0x1080)] {
            put(&mut b, 0x200 + o, v);
        }
        for (i, (n, v)) in names.iter().enumerate() {
            let (code, text) = (0x100 + 8 * i, 0x140 + 0x20 * i);
            put(&mut b, 0x240 + 4 * i, 0x1000 + code as u32);
            put(&mut b, 0x260 + 4 * i, 0x1000 + text as u32);
            b[0x280 + 2 * i] = i as u8;
            b[0x200 + code] = 0xb8;
            put(&mut b, 0x200 + code + 1, *v);
            b[0x200 + code + 5] = 0xc3;
            b[0x200 + text..0x200 + text + n.len()].copy_from_slice(n.as_bytes());
        }
        b
    }

    #[test]
    fn reads_svrs_version() {
        let b = dll(&[("svr_api_version", 2), ("svr_dll_version", 49)]);
        assert_eq!(exported_number(&b, "svr_dll_version"), Some(49));
        assert_eq!(exported_number(&b, "svr_dll"), None);
        for n in [0, 1, 0x3c, 0x80, 0x150, 0x250, 0x310] {
            assert_eq!(exported_number(&b[..n], "svr_dll_version"), None); // a file cut short
        }
        assert_eq!(exported_number(&[0xff; 4096], "svr_dll_version"), None);
    }

    #[test]
    fn reads_the_newest_release() {
        let h = "HTTP/1.1 302 Found\r\nServer: github.com\r\nLocation: https://github.com/crashfort/SourceDemoRender/releases/download/49/svr.zip\r\n\r\n";
        assert_eq!(release_in(h), Some(49));
        assert_eq!(release_in("HTTP/1.1 200 OK\r\n\r\n"), None);
        assert_eq!(release_in("location: https://example.com/login\r\n"), None);
    }

    #[test]
    fn says_what_svr_needs() {
        let d = Some(Path::new("svr"));
        assert_eq!(state(None, false, None, Some(49)), "missing");
        assert_eq!(state(d, false, Some(49), Some(49)), "incomplete");
        assert_eq!(state(d, true, Some(48), Some(49)), "outdated");
        for (have, newest) in [(Some(49), Some(49)), (Some(50), Some(49)), (Some(48), None), (None, Some(49)), (None, None)] {
            assert_eq!(state(d, true, have, newest), "ok"); // nothing to say when it isn't known
        }
    }

    /// The real thing, from GitHub: cargo test -- --ignored
    #[test]
    #[ignore]
    fn installs_the_newest() {
        let d = std::env::temp_dir().join(format!("tasurf_svr_{}", std::process::id()));
        let dir = fetch(&d.join("part"), &d).unwrap();
        let v = version(&dir).unwrap();
        assert!(v >= 49 && dir == d.join(format!("svr-{}", v)), "{}", dir.display());
        assert_eq!(fetch(&d.join("part"), &d).unwrap(), d.join(format!("svr-{}_2", v)));
        std::fs::remove_dir_all(&d).unwrap();
    }
}
