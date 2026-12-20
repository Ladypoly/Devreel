//! Pictures and clips of a window or web page, so agents need no capture tool of their own.
//! Only what is asked for by name: never the whole screen, which may show private things.

use crate::{AddReq, Error, Result, bad, ctx, random_hex};
use serde_json::{Value, json};
use std::{
    fs,
    io::ErrorKind,
    net::TcpStream,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread::sleep,
    time::{Duration, Instant},
};

pub const MAX_SECS: f64 = 120.0;

/// For web pages; a window has its own size.
pub struct Page {
    pub width: u32,
    pub height: u32,
    pub wait: Duration,
}

impl Default for Page {
    fn default() -> Page {
        Page { width: 1440, height: 900, wait: Duration::from_secs(2) }
    }
}

/// "1280x720"
pub fn size(s: &str) -> std::result::Result<(u32, u32), String> {
    let (w, h) = s.split_once('x').ok_or("use a size like 1280x720")?;
    match (w.parse(), h.parse()) {
        (Ok(w @ 100..=4000), Ok(h @ 100..=4000)) => Ok((w, h)),
        _ => Err("width and height must be 100 to 4000".into()),
    }
}

/// "10s", "1.5s" or "10"
pub fn secs(s: &str) -> std::result::Result<f64, String> {
    match s.strip_suffix('s').unwrap_or(s).parse::<f64>() {
        Ok(n) if n > 0.0 && n <= MAX_SECS => Ok(n),
        _ => Err(format!("use seconds like 10s, at most {MAX_SECS}s")),
    }
}

fn address(what: &str, cwd: &Path) -> Option<String> {
    let low = what.to_lowercase();
    if low.starts_with("http://") || low.starts_with("https://") {
        return Some(what.into());
    }
    let local = |h: &str| low.strip_prefix(h).is_some_and(|r| r.is_empty() || r.starts_with([':', '/']));
    if local("localhost") || local("127.0.0.1") {
        return Some(format!("http://{what}"));
    }
    let file = cwd.join(what);
    let page = [".html", ".htm", ".svg"].iter().any(|e| low.ends_with(e)) && file.is_file();
    page.then(|| {
        let path = file.to_string_lossy().replace('\\', "/").replace('%', "%25").replace('#', "%23").replace('?', "%3F");
        format!("file:///{}", path.trim_start_matches('/'))
    })
}

/// A new file name in a folder of our own; leftovers of earlier days go.
pub fn temp(ext: &str) -> Result<PathBuf> {
    let dir = std::env::temp_dir().join("devreel-captures");
    fs::create_dir_all(&dir)?;
    for f in fs::read_dir(&dir)?.flatten() {
        let old = f.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|e| e.as_secs() > 86_400));
        if old {
            let _ = fs::remove_file(f.path());
        }
    }
    Ok(dir.join(format!("{}.{ext}", &random_hex()[..12])))
}

pub fn shot(what: &str, cwd: &Path, out: &Path, page: &Page) -> Result<()> {
    match address(what, cwd) {
        Some(url) => web(&url, out, page),
        None => window::shot(what, out),
    }
}

pub fn rec(what: &str, cwd: &Path, out: &Path, secs: f64, fps: u32) -> Result<()> {
    if address(what, cwd).is_some() {
        return bad("rec works with windows; open the page in a browser and name its window title");
    }
    window::rec(what, out, secs, fps)
}

/// `shot:Title`, `shot:http://…`, `rec:Title`, `rec:10s Title`
pub fn is_spec(s: &str) -> bool {
    s.starts_with("shot:") || s.starts_with("rec:")
}

/// Where a media argument points: a capture stays as written.
pub fn media_path(cwd: &Path, s: &str) -> PathBuf {
    if is_spec(s) { s.into() } else { cwd.join(s) }
}

/// Deletes its files once the entry has copied them.
pub struct Temps(Vec<PathBuf>);

impl Drop for Temps {
    fn drop(&mut self) {
        for f in &self.0 {
            let _ = fs::remove_file(f);
        }
    }
}

/// Takes the captures an entry asks for and puts the files in their place.
pub fn expand(r: &mut AddReq) -> Result<Temps> {
    let mut made = Temps(vec![]);
    for m in &mut r.media {
        let Some(spec) = m.path.to_str().filter(|s| is_spec(s)) else { continue };
        let (how, what) = spec.split_once(':').unwrap();
        let what = what.trim();
        let file = temp(if how == "rec" { "mp4" } else { "png" })?;
        made.0.push(file.clone());
        if how == "rec" {
            // "10s Title"; a title may itself start with a number
            let timed = what.split_once(' ').filter(|(t, _)| t.ends_with('s')).and_then(|(t, w)| Some((secs(t).ok()?, w)));
            let (len, what) = timed.unwrap_or((5.0, what));
            rec(what, &r.cwd, &file, len, 30)?;
        } else {
            shot(what, &r.cwd, &file, &Page::default())?;
        }
        m.path = file;
    }
    Ok(made)
}

// ---- web pages

fn browser() -> Result<PathBuf> {
    if let Some(p) = std::env::var_os("DEVREEL_BROWSER") {
        return Ok(p.into());
    }
    let mut all: Vec<PathBuf> = vec![];
    if cfg!(windows) {
        for root in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"].iter().filter_map(std::env::var_os) {
            for app in ["Google/Chrome", "Microsoft/Edge", "Chromium", "BraveSoftware/Brave-Browser"] {
                for exe in ["chrome.exe", "msedge.exe", "brave.exe"] {
                    all.push(Path::new(&root).join(app).join("Application").join(exe));
                }
            }
        }
    } else if cfg!(target_os = "macos") {
        for app in ["Google Chrome", "Microsoft Edge", "Chromium", "Brave Browser"] {
            all.push(format!("/Applications/{app}.app/Contents/MacOS/{app}").into());
        }
    } else {
        let names = ["google-chrome", "google-chrome-stable", "chromium", "chromium-browser", "microsoft-edge"];
        let path = std::env::var_os("PATH").unwrap_or_default();
        all.extend(std::env::split_paths(&path).flat_map(|d| names.map(|n| d.join(n))));
    }
    match all.into_iter().find(|p| p.is_file()) {
        Some(p) => Ok(p),
        None => bad("no Chrome or Edge found; set DEVREEL_BROWSER to its program file"),
    }
}

/// A running browser; closed and cleaned up when dropped.
struct Browser {
    child: Child,
    /// Its own profile: never the user's cookies or sign-ins.
    profile: PathBuf,
}

impl Drop for Browser {
    fn drop(&mut self) {
        let t = Instant::now();
        while matches!(self.child.try_wait(), Ok(None)) && t.elapsed() < Duration::from_secs(2) {
            sleep(Duration::from_millis(20));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        // Helper processes let go of the profile a moment later.
        for _ in 0..40 {
            if fs::remove_dir_all(&self.profile).is_ok() || !self.profile.exists() {
                break;
            }
            sleep(Duration::from_millis(50));
        }
    }
}

type Socket = tungstenite::WebSocket<TcpStream>;

/// Reads messages until `want` gives something. The socket's timeout ends a silent wait.
fn until<T>(ws: &mut Socket, by: Instant, want: impl Fn(&Value) -> Option<T>) -> Result<T> {
    let lost = |e: &dyn std::fmt::Display| Error::Internal(format!("browser: {e}"));
    while Instant::now() < by {
        match ws.read() {
            Ok(tungstenite::Message::Text(t)) => {
                let v: Value = serde_json::from_str(&t).map_err(|e| lost(&e))?;
                if let Some(out) = want(&v) {
                    return Ok(out);
                }
            }
            Ok(_) => {}
            Err(tungstenite::Error::Io(e)) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(e) => return Err(lost(&e)),
        }
    }
    bad("the browser did not answer in time")
}

fn ask(ws: &mut Socket, id: u32, method: &str, params: Value) -> Result<Value> {
    let msg = json!({"id": id, "method": method, "params": params}).to_string();
    ws.send(msg.into()).map_err(|e| Error::Internal(format!("browser: {e}")))?;
    let v = until(ws, Instant::now() + Duration::from_secs(30), |v| (v["id"] == id).then(|| v.clone()))?;
    match v["error"]["message"].as_str() {
        Some(e) => Err(Error::Internal(format!("browser: {method}: {e}"))),
        None => Ok(v["result"].clone()),
    }
}

/// The browser's own `--screenshot` lays a page out at one size and takes the picture at
/// another, which leaves games with a fixed canvas half empty. So it is remote-controlled.
fn web(url: &str, out: &Path, page: &Page) -> Result<()> {
    let profile = std::env::temp_dir().join(format!("devreel-browser-{}", &random_hex()[..12]));
    fs::create_dir_all(&profile)?;
    let mut data = std::ffi::OsString::from("--user-data-dir=");
    data.push(&profile);
    let mut c = Command::new(browser()?);
    c.args(["--headless=new", "--remote-debugging-port=0", "--no-first-run", "--no-default-browser-check"])
        .args(["--hide-scrollbars", "--mute-audio"])
        .arg(data)
        .arg("about:blank")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    ctx::quiet(&mut c, false);
    let child = c.spawn().map_err(|e| Error::Bad(format!("browser did not start: {e}")))?;
    let run = Browser { child, profile };

    let t = Instant::now();
    let failed = |e: &dyn std::fmt::Display| Error::Internal(format!("browser: {e}"));
    let target = loop {
        let port = fs::read_to_string(run.profile.join("DevToolsActivePort")).unwrap_or_default();
        if let Some(port) = port.lines().next().and_then(|p| p.parse::<u16>().ok())
            && let Ok(r) = ureq::get(&format!("http://127.0.0.1:{port}/json/list")).timeout(Duration::from_secs(5)).call()
            && let Ok(all) = r.into_json::<Vec<Value>>()
            && let Some(ws) = all.iter().find(|t| t["type"] == "page").and_then(|t| t["webSocketDebuggerUrl"].as_str())
        {
            break (port, ws.to_string());
        }
        if t.elapsed() > Duration::from_secs(20) {
            return bad("the browser did not start in time");
        }
        sleep(Duration::from_millis(15));
    };
    let tcp = TcpStream::connect(("127.0.0.1", target.0))?;
    tcp.set_nodelay(true)?;
    tcp.set_read_timeout(Some(Duration::from_millis(500)))?;
    let limits = tungstenite::protocol::WebSocketConfig::default().max_message_size(None).max_frame_size(None);
    let (mut ws, _) = tungstenite::client::client_with_config(target.1, tcp, Some(limits)).map_err(|e| failed(&e))?;

    let screen = json!({"width": page.width, "height": page.height, "deviceScaleFactor": 2, "mobile": false});
    ask(&mut ws, 1, "Emulation.setDeviceMetricsOverride", screen)?;
    ask(&mut ws, 2, "Page.enable", json!({}))?;
    // Otherwise the picture would show the browser's own error page.
    if let Some(why) = ask(&mut ws, 3, "Page.navigate", json!({"url": url}))?["errorText"].as_str().filter(|s| !s.is_empty()) {
        return bad(format!("{url} does not open ({why}); is the dev server running?"));
    }
    // A page that streams forever never counts as loaded; take it as it is.
    let _ = until(&mut ws, Instant::now() + Duration::from_secs(15), |v| (v["method"] == "Page.loadEventFired").then_some(()));
    sleep(page.wait);
    let got = ask(&mut ws, 4, "Page.captureScreenshot", json!({"format": "png"}))?;
    let _ = ws.send(json!({"id": 5, "method": "Browser.close"}).to_string().into());
    let Some(png) = got["data"].as_str().and_then(unbase64) else { return bad(format!("the browser made no picture of {url}")) };
    fs::write(out, png)?;
    Ok(())
}

fn unbase64(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    let (mut acc, mut bits) = (0u32, 0);
    for b in s.trim_end_matches('=').bytes() {
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        acc = acc << 6 | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    Some(out)
}

// ---- windows

#[cfg(not(windows))]
pub mod window {
    use super::*;

    const NO: &str = "window capture works on Windows only so far; attach a file, or use shot with a web address";

    pub fn list() -> Result<String> {
        bad(NO)
    }
    pub fn shot(_: &str, _: &Path) -> Result<()> {
        bad(NO)
    }
    pub fn rec(_: &str, _: &Path, _: f64, _: u32) -> Result<()> {
        bad(NO)
    }
}

#[cfg(windows)]
pub mod window {
    use super::*;
    use crate::derive;
    use std::{ffi::c_void, io::Write, mem::size_of, ptr::null_mut, sync::mpsc::sync_channel};
    use windows_sys::Win32::{
        Foundation::{CloseHandle, HWND, LPARAM, RECT},
        Graphics::{
            Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute},
            Gdi::{
                BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC,
                DeleteObject, GdiFlush, HBITMAP, HDC, SelectObject,
            },
        },
        Storage::Xps::PrintWindow,
        System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW},
        UI::{
            HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext},
            WindowsAndMessaging::{
                EnumWindows, GetClassNameW, GetClientRect, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindow,
                IsWindowVisible,
            },
        },
    };

    struct Win {
        hwnd: HWND,
        title: String,
        program: String,
        console: bool,
    }

    fn text(f: impl Fn(*mut u16, i32) -> i32) -> String {
        let mut b = [0u16; 512];
        let n = f(b.as_mut_ptr(), b.len() as i32);
        String::from_utf16_lossy(&b[..n.max(0) as usize])
    }

    fn program(hwnd: HWND) -> String {
        unsafe {
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if p.is_null() {
                return String::new();
            }
            let mut b = [0u16; 1024];
            let mut n = b.len() as u32;
            let ok = QueryFullProcessImageNameW(p, 0, b.as_mut_ptr(), &mut n);
            CloseHandle(p);
            let path = if ok != 0 { String::from_utf16_lossy(&b[..n as usize]) } else { String::new() };
            Path::new(&path).file_stem().unwrap_or_default().to_string_lossy().into_owned()
        }
    }

    /// Visible windows, front to back.
    fn all() -> Vec<Win> {
        unsafe extern "system" fn each(hwnd: HWND, out: LPARAM) -> i32 {
            let out = unsafe { &mut *(out as *mut Vec<Win>) };
            unsafe {
                let mut hidden = 0u32;
                DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED as u32, (&raw mut hidden).cast(), 4);
                if IsWindowVisible(hwnd) == 0 || hidden != 0 {
                    return 1;
                }
                let title = text(|p, n| GetWindowTextW(hwnd, p, n));
                if !title.trim().is_empty() {
                    let class = text(|p, n| GetClassNameW(hwnd, p, n));
                    let console = ["ConsoleWindowClass", "CASCADIA_HOSTING_WINDOW_CLASS", "mintty"].contains(&&*class);
                    out.push(Win { hwnd, title, program: program(hwnd), console });
                }
            }
            1
        }
        let mut out: Vec<Win> = vec![];
        unsafe { EnumWindows(Some(each), &raw mut out as LPARAM) };
        out
    }

    pub fn list() -> Result<String> {
        Ok(all().iter().map(|w| format!("{}  [{}]", w.title, w.program)).collect::<Vec<_>>().join("\n"))
    }

    /// How well a window fits the name; lower is better.
    pub(super) fn rank(want: &str, title: &str, program: &str, console: bool) -> Option<u8> {
        let (want, title, program) = (want.to_lowercase(), title.to_lowercase(), program.to_lowercase());
        if title == want {
            return Some(0);
        }
        // A terminal shows the running command, so it would match every `devreel shot Name`.
        if console {
            return None;
        }
        if program == want {
            Some(1)
        } else if title.starts_with(&want) {
            Some(2)
        } else {
            title.contains(&want).then_some(3)
        }
    }

    fn find(want: &str) -> Result<HWND> {
        if want.trim().is_empty() {
            return bad("name a window or web address; `devreel shot --list` shows the windows");
        }
        let mut hits: Vec<(u8, Win)> =
            all().into_iter().filter_map(|w| Some((rank(want, &w.title, &w.program, w.console)?, w))).collect();
        hits.sort_by_key(|h| h.0); // stable: the front window stays first
        let Some(best) = hits.first().map(|h| h.0) else {
            return bad(format!("no window matches \"{want}\"; `devreel shot --list` shows them"));
        };
        hits.retain(|h| h.0 == best);
        if hits.len() > 1 {
            let names: Vec<_> = hits.iter().take(6).map(|(_, w)| format!("\"{}\" [{}]", w.title, w.program)).collect();
            return bad(format!("{} windows match; use more of the title: {}", hits.len(), names.join(", ")));
        }
        let hwnd = hits[0].1.hwnd;
        if unsafe { IsIconic(hwnd) } != 0 {
            return bad(format!("\"{}\" is minimised; restore it first", hits[0].1.title));
        }
        Ok(hwnd)
    }

    /// Reads a window's content, also when other windows cover it.
    struct Grab {
        hwnd: HWND,
        dc: HDC,
        bmp: HBITMAP,
        bits: *const u8,
        w: usize,
        h: usize,
    }

    impl Grab {
        fn new(hwnd: HWND) -> Result<Grab> {
            unsafe {
                let mut r: RECT = std::mem::zeroed();
                GetClientRect(hwnd, &mut r);
                let (w, h) = (r.right, r.bottom);
                if w < 8 || h < 8 {
                    return bad("the window has no content to capture");
                }
                let dc = CreateCompatibleDC(null_mut());
                let mut info: BITMAPINFO = std::mem::zeroed();
                info.bmiHeader = BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h, // top row first
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    ..std::mem::zeroed()
                };
                let mut bits: *mut c_void = null_mut();
                let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
                if bmp.is_null() {
                    DeleteDC(dc);
                    return Err(Error::Internal("no memory for the picture".into()));
                }
                SelectObject(dc, bmp);
                Ok(Grab { hwnd, dc, bmp, bits: bits.cast(), w: w as usize, h: h as usize })
            }
        }

        /// BGRX rows, or None when the window is gone.
        fn frame(&mut self) -> Option<&[u8]> {
            const CLIENT_ONLY: u32 = 1;
            const FULL_CONTENT: u32 = 2; // includes what the GPU draws
            unsafe {
                if IsWindow(self.hwnd) == 0 || PrintWindow(self.hwnd, self.dc, CLIENT_ONLY | FULL_CONTENT) == 0 {
                    return None;
                }
                GdiFlush();
                Some(std::slice::from_raw_parts(self.bits, self.w * self.h * 4))
            }
        }
    }

    impl Drop for Grab {
        fn drop(&mut self) {
            unsafe {
                DeleteDC(self.dc);
                DeleteObject(self.bmp);
            }
        }
    }

    fn open(want: &str) -> Result<Grab> {
        // Real pixels, not a picture scaled for old programs.
        unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
        Grab::new(find(want)?)
    }

    /// Some programs refuse to be read and give one flat black.
    fn check(px: &[u8]) -> Result<()> {
        if px.as_chunks::<4>().0.iter().all(|p| p[0] == 0 && p[1] == 0 && p[2] == 0) {
            return bad("the window gave only black; is it still loading, or protected?");
        }
        Ok(())
    }

    pub fn shot(want: &str, out: &Path) -> Result<()> {
        let mut g = open(want)?;
        let (w, h) = (g.w as u32, g.h as u32);
        let Some(px) = g.frame() else { return bad("the window could not be read") };
        check(px)?;
        let rgb: Vec<u8> = px.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0]]).collect();
        image::save_buffer_with_format(out, &rgb, w, h, image::ColorType::Rgb8, image::ImageFormat::Png)
            .map_err(|e| Error::Internal(format!("{}: {e}", out.display())))
    }

    pub fn rec(want: &str, out: &Path, secs: f64, fps: u32) -> Result<()> {
        let mut g = open(want)?;
        match g.frame() {
            Some(px) => check(px)?,
            None => return bad("the window could not be read"),
        }
        let mut c = derive::tool("ffmpeg");
        c.args(["-nostdin", "-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "bgr0"])
            .args(["-s", &format!("{}x{}", g.w, g.h), "-r", &fps.to_string(), "-i", "pipe:0"])
            .args(["-vf", "crop=trunc(iw/2)*2:trunc(ih/2)*2,scale=out_color_matrix=bt709:out_range=tv"])
            .args(["-c:v", "libx264", "-preset", "veryfast", "-crf", "18", "-pix_fmt", "yuv420p"])
            .args(["-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709"])
            .args(["-movflags", "+faststart", "-f", "mp4"])
            .arg(out)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        let mut child = c.spawn().map_err(|e| Error::Bad(format!("recording needs ffmpeg: {e}")))?;
        let mut pipe = child.stdin.take().unwrap();
        // Encoding must not delay the next picture.
        let (tx, rx) = sync_channel::<(Vec<u8>, u64)>(6);
        let writer = std::thread::spawn(move || {
            for (px, times) in rx {
                for _ in 0..times {
                    if pipe.write_all(&px).is_err() {
                        return;
                    }
                }
            }
        });
        let total = (secs * fps as f64).round().max(1.0) as u64;
        let start = Instant::now();
        let mut sent = 0;
        while sent < total {
            let due = start + Duration::from_secs_f64(sent as f64 / fps as f64);
            std::thread::sleep(due.saturating_duration_since(Instant::now()));
            let Some(px) = g.frame() else { break }; // closed: keep what we have
            // A slow picture stands for the ones that were missed, so the speed stays right.
            let now = ((start.elapsed().as_secs_f64() * fps as f64) as u64 + 1).clamp(sent + 1, total);
            if tx.send((px.to_vec(), now - sent)).is_err() {
                break;
            }
            sent = now;
        }
        drop(tx);
        let _ = writer.join();
        let done = child.wait_with_output()?;
        if !done.status.success() {
            return Err(Error::Internal(format!("ffmpeg: {}", String::from_utf8_lossy(&done.stderr).trim())));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_addresses_and_lengths() {
        let here = Path::new(env!("CARGO_MANIFEST_DIR"));
        assert_eq!(address("localhost:5173/a", here).unwrap(), "http://localhost:5173/a");
        assert_eq!(address("HTTPS://x.dev", here).unwrap(), "HTTPS://x.dev");
        assert_eq!(address("Localhost Simulator", here), None);
        assert_eq!(address("missing.html", here), None);
        assert!(address("ui/index.html", here).unwrap().starts_with("file:///"));
        assert_eq!(unbase64("aGk+/w==").unwrap(), [b'h', b'i', b'>', 0xff]);
        assert_eq!((secs("10s"), secs("1.5")), (Ok(10.0), Ok(1.5)));
        assert!(secs("0s").is_err() && secs("121").is_err() && secs("ten").is_err());
        assert!(size("1280x720").is_ok() && size("1280").is_err() && size("9x9").is_err());
        assert!(is_spec("shot:x") && !is_spec("C:/shot.png"));
    }

    #[cfg(windows)]
    #[test]
    fn window_names() {
        use window::rank;
        assert_eq!(rank("Emberfall", "emberfall", "x", false), Some(0));
        assert_eq!(rank("ember", "Game", "Ember", false), Some(1));
        assert!(rank("ember", "Emberfall", "x", false) < rank("ember", "My Emberfall", "x", false));
        assert_eq!(rank("ember", "devreel shot ember", "x", true), None, "the terminal that runs devreel");
        assert_eq!(rank("ember", "Notes", "x", false), None);
    }
}
