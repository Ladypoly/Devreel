//! CLI side: talk to the daemon, start it if needed, spool if it cannot be reached.

use crate::{AddReq, BriefReq, Error, Result, bad, capture, ctx, daemon, now_ms, random_hex};
use serde::Serialize;
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread::sleep,
    time::{Duration, Instant},
};

pub fn spool_dir(home: &Path) -> PathBuf {
    home.join("spool")
}

/// `None` = no devreel daemon answered.
fn post(home: &Path, route: &str, body: &impl Serialize) -> Option<Result<String>> {
    post_v(home, route, body).map(|(r, _)| r)
}

fn post_v(home: &Path, route: &str, body: &impl Serialize) -> Option<(Result<String>, String)> {
    let info: daemon::Info = serde_json::from_slice(&fs::read(daemon::info_file(home)).ok()?).ok()?;
    // Windows retries refused local connects for about 2 s; the short timeout skips that.
    let http = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_millis(250))
        .timeout_read(Duration::from_secs(60))
        .build();
    let res = match http.post(&format!("http://127.0.0.1:{}{route}", info.port)).send_json(body) {
        Ok(r) | Err(ureq::Error::Status(_, r)) => r,
        Err(_) => return None,
    };
    let version = res.header("x-devreel")?.to_string(); // else: some other program took the port of a dead daemon
    let status = res.status();
    let mut text = String::new(); // a story can pass the 10 MB limit of into_string
    res.into_reader().read_to_string(&mut text).ok()?;
    let result = match status {
        200..=299 => Ok(text),
        400..=499 => Err(Error::Bad(text)),
        _ => Err(Error::Internal(text)),
    };
    Some((result, version))
}

/// Starts the daemon if needed, and replaces one left over from an older devreel.
pub fn ensure(home: &Path) -> Result<()> {
    let num = |v: &str| v.split('.').map(|n| n.parse().unwrap_or(0)).collect::<Vec<u32>>();
    let mut child: Option<Child> = None;
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(5) {
        if let Some((_, v)) = post_v(home, "/health", &()) {
            if num(&v) >= num(env!("CARGO_PKG_VERSION")) {
                return Ok(());
            }
            stop(home)?;
            child = None;
        }
        match &mut child {
            None => child = Some(start_daemon(home)?),
            Some(c) => match c.try_wait()? {
                // Another daemon holds the lock: about to answer, or about to exit. Try again soon.
                Some(s) if s.success() => {
                    sleep(Duration::from_millis(50));
                    child = None;
                }
                Some(_) => break,
                None => {}
            },
        }
        sleep(Duration::from_millis(15));
    }
    Err(Error::Internal("devreel daemon did not start; see daemon.log in the devreel home folder".into()))
}

pub fn call(home: &Path, route: &str, body: &impl Serialize) -> Result<String> {
    match post_v(home, route, body) {
        // An old daemon may not know this route or field; a retry is safe, adds carry a key.
        Some((Err(_), v)) if v != env!("CARGO_PKG_VERSION") => {}
        Some((r, _)) => return r,
        None => {}
    }
    ensure(home)?;
    post(home, route, body).unwrap_or_else(|| Err(Error::Internal("devreel daemon stopped answering".into())))
}

/// Prints the timeline's address and opens it.
pub fn open(home: &Path, cwd: PathBuf, print_only: bool) -> Result<String> {
    let page = call(home, "/page", &BriefReq { cwd })?;
    let info: daemon::Info = serde_json::from_slice(&fs::read(daemon::info_file(home))?)
        .map_err(|e| Error::Internal(format!("daemon.json: {e}")))?;
    let url = format!("http://127.0.0.1:{}{page}", info.port);
    if !print_only {
        let (cmd, args): (&str, &[&str]) = if cfg!(windows) {
            ("rundll32", &["url.dll,FileProtocolHandler"]) // `start` would cut the address at '&'
        } else if cfg!(target_os = "macos") {
            ("open", &[])
        } else {
            ("xdg-open", &[])
        };
        let _ = Command::new(cmd).args(args).arg(&url).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
    }
    Ok(url)
}

/// Stops a running daemon; never starts one.
pub fn stop(home: &Path) -> Result<String> {
    if post(home, "/stop", &()).is_none() {
        return Ok("not running".into());
    }
    let t = Instant::now();
    while daemon::info_file(home).exists() && t.elapsed() < Duration::from_secs(5) {
        sleep(Duration::from_millis(15));
    }
    Ok("stopped".into())
}

pub fn add(home: &Path, mut r: AddReq) -> Result<String> {
    r.normalize()?;
    let _captures = capture::expand(&mut r)?; // deleted when this returns
    r.key.get_or_insert_with(random_hex);
    r.ts.get_or_insert_with(now_ms);
    match call(home, "/add", &r) {
        Err(Error::Internal(why)) => {
            spool(home, r).map_err(|e| {
                Error::Internal(format!(
                    "{why}; queueing failed too: {e}. In a sandbox? Run `devreel find` once outside it to start the daemon"
                ))
            })?;
            eprintln!("devreel: {why}");
            Ok("queued".into())
        }
        other => other,
    }
}

fn spool(home: &Path, mut r: AddReq) -> Result<()> {
    let dir = spool_dir(home);
    fs::create_dir_all(&dir)?;
    let key = random_hex(); // file name only: r.key may hold characters Windows forbids
    // Branch, commit and media can all change before the daemon gets to this.
    r.ctx = Some(ctx::resolve(&r.cwd, &ctx::load_cache(home))?.0);
    for (i, m) in r.media.iter_mut().enumerate() {
        let name = m.path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let copy = dir.join(format!("{key}-{i}-{name}.media"));
        // Keep an svg recognisable: that check needs the extension.
        let copy = match m.path.extension() {
            Some(e) if e.eq_ignore_ascii_case("svg") => copy.with_extension("svg"),
            _ => copy,
        };
        if !m.path.is_file() {
            return bad(format!("media not found: {}", m.path.display()));
        }
        fs::copy(&m.path, &copy)?;
        m.path = copy;
    }
    daemon::write_atomic(&dir.join(format!("{key}.json")), &serde_json::to_vec(&r).unwrap())?;
    Ok(())
}

fn start_daemon(home: &Path) -> Result<Child> {
    fs::create_dir_all(home)?;
    let log = fs::OpenOptions::new().create(true).append(true).open(home.join("daemon.log"))?;
    let mut c = Command::new(std::env::current_exe()?);
    c.arg("serve").current_dir(home).stdin(Stdio::null()).stdout(Stdio::null()).stderr(log);
    c.env("DEVREEL_HOME", home);
    Ok(spawn_detached(c)?)
}

#[cfg(windows)]
fn spawn_detached(mut c: Command) -> std::io::Result<Child> {
    use std::os::windows::process::CommandExt;
    use windows_sys::Win32::{
        Foundation::{HANDLE_FLAG_INHERIT, SetHandleInformation},
        System::Console::{GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE},
    };
    // Otherwise the daemon keeps the caller's output pipe open and the agent's shell tool hangs.
    for id in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
        unsafe { SetHandleInformation(GetStdHandle(id), HANDLE_FLAG_INHERIT, 0) };
    }
    const NO_WINDOW_NEW_GROUP: u32 = 0x0800_0000 | 0x0000_0200;
    const BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
    // Agent shells often run in a job that kills its children; leave it where that is allowed.
    c.creation_flags(NO_WINDOW_NEW_GROUP | BREAKAWAY_FROM_JOB)
        .spawn()
        .or_else(|_| c.creation_flags(NO_WINDOW_NEW_GROUP).spawn())
}

#[cfg(unix)]
fn spawn_detached(mut c: Command) -> std::io::Result<Child> {
    use std::os::unix::process::CommandExt;
    c.process_group(0).spawn()
}
