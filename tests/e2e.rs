//! Drives the real binary. Each test has its own DEVREEL_HOME and port, so ~/.devreel is never touched.

use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    time::{Duration, Instant},
};

struct Env {
    _tmp: tempfile::TempDir,
    home: PathBuf,
    repo: PathBuf,
}

impl Env {
    fn new() -> Env {
        let tmp = tempfile::tempdir().unwrap();
        let (home, repo) = (tmp.path().join("home"), tmp.path().join("repo"));
        fs::create_dir_all(&repo).unwrap();
        Env { _tmp: tmp, home, repo }
    }

    fn with_commit() -> Env {
        let e = Env::new();
        git(&e.repo, &["init", "-q", "-b", "main"]);
        e.commit();
        e
    }

    fn commit(&self) {
        git(&self.repo, &["commit", "-q", "--allow-empty", "-m", "x"]);
    }

    fn raw(&self, dir: &Path, agent: &str, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_devreel"))
            .args(args)
            .current_dir(dir)
            .env("DEVREEL_HOME", &self.home)
            .env("DEVREEL_PORT", "0")
            .env("DEVREEL_AGENT", agent)
            .output()
            .unwrap()
    }

    fn ok(&self, args: &[&str]) -> String {
        self.ok_in(&self.repo, args)
    }

    fn ok_in(&self, dir: &Path, args: &[&str]) -> String {
        let o = self.raw(dir, "claude", args);
        assert!(o.status.success(), "{args:?}: {}", String::from_utf8_lossy(&o.stderr));
        String::from_utf8(o.stdout).unwrap().trim().to_string()
    }

    fn err(&self, args: &[&str]) -> String {
        let o = self.raw(&self.repo, "claude", args);
        assert!(!o.status.success(), "{args:?} should fail");
        String::from_utf8(o.stderr).unwrap()
    }

    fn port(&self) -> u64 {
        let v: serde_json::Value =
            serde_json::from_slice(&fs::read(self.home.join("daemon.json")).unwrap()).unwrap();
        v["port"].as_u64().unwrap()
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        self.raw(&self.repo, "test", &["stop"]);
    }
}

fn git(dir: &Path, args: &[&str]) {
    let o = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false"])
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(o.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&o.stderr));
}

/// "image 1x2 (note: x): C:\\a\\b.png" -> the path
fn media_path(line: &str) -> String {
    let end = line.find(" \"").unwrap_or(line.len());
    line[..end].rsplit_once(": ").unwrap().1.to_string()
}

/// Enough of a PNG for type and size detection; `salt` makes the content unique.
fn png(path: &Path, w: u32, h: u32, salt: u8) {
    let mut b = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    b.extend(w.to_be_bytes());
    b.extend(h.to_be_bytes());
    b.extend([8, 6, 0, 0, 0, salt]);
    fs::write(path, b).unwrap();
}

#[test]
fn many_agents_cold_start_lose_nothing() {
    let e = Env::with_commit();
    let ids: Vec<String> = std::thread::scope(|s| {
        let hs: Vec<_> = (0..8)
            .map(|a| {
                let e = &e;
                s.spawn(move || {
                    let agent = format!("agent{a}");
                    (0..5)
                        .map(|i| {
                            let o = e.raw(&e.repo, &agent, &["add", &format!("entry {a}-{i}")]);
                            assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
                            String::from_utf8(o.stdout).unwrap().trim().to_string()
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        hs.into_iter().flat_map(|h| h.join().unwrap()).collect()
    });
    assert!(!ids.contains(&"queued".to_string()), "all must reach the daemon: {ids:?}");
    assert_eq!(ids.iter().collect::<HashSet<_>>().len(), 40);
    assert_eq!(e.ok(&["find", "-n", "100"]).lines().count(), 40);
    assert_eq!(e.ok(&["find", "--agent", "agent3"]).lines().count(), 5);
}

#[test]
fn worktrees_and_subfolders_share_one_timeline() {
    let e = Env::with_commit();
    let wt = e.repo.parent().unwrap().join("wt");
    git(&e.repo, &["worktree", "add", "-q", "-b", "feat/ui", wt.to_str().unwrap()]);
    let sub = e.repo.join("a/b");
    fs::create_dir_all(&sub).unwrap();
    e.ok_in(&sub, &["add", "from main"]);
    let id = e.ok_in(&wt, &["add", "from worktree"]);
    assert_eq!(e.ok(&["find"]).lines().count(), 2);
    assert!(e.ok(&["find", "--branch", "feat/ui"]).starts_with(&id));
    assert!(e.ok(&["get", &id]).contains("branch: feat/ui\ncommit: "));
    // packed refs must resolve as well
    git(&e.repo, &["pack-refs", "--all"]);
    let id = e.ok_in(&wt, &["add", "packed"]);
    assert!(e.ok(&["get", &id]).contains("branch: feat/ui\ncommit: "));
}

#[test]
fn project_survives_its_first_commit() {
    let e = Env::new();
    git(&e.repo, &["init", "-q", "-b", "main"]);
    e.ok(&["add", "before"]);
    e.commit();
    e.ok(&["add", "after"]);
    assert_eq!(e.ok(&["find"]).lines().count(), 2);
}

#[test]
fn pin_file_joins_folders_and_is_validated() {
    let e = Env::new();
    let other = e.repo.parent().unwrap().join("other");
    fs::create_dir_all(&other).unwrap();
    for d in [&e.repo, &other] {
        fs::write(d.join(".devreel.toml"), "id = \"my-game\"\n").unwrap();
    }
    e.ok(&["add", "one"]);
    e.ok_in(&other, &["add", "two"]);
    assert_eq!(e.ok(&["find"]).lines().count(), 2);
    fs::write(e.repo.join(".devreel.toml"), "id = \"../../evil\"\n").unwrap();
    assert!(e.err(&["add", "x"]).contains(".devreel.toml"));
}

#[test]
fn media_is_copied_deduped_and_checked() {
    let e = Env::with_commit();
    let shot = e.repo.join("shot.png");
    png(&shot, 640, 360, 1);
    let a = e.ok(&["add", "first", "-m", "shot.png", "-c", "main menu glow", "-s", "menu"]);
    let b = e.ok(&["add", "same shot", "-m", "shot.png"]);
    png(&shot, 800, 600, 2); // agent overwrites its screenshot
    let c = e.ok(&["add", "new shot", "-m", "shot.png", "-s", "menu"]);

    let line = |id: &str| {
        e.ok(&["get", id]).lines().find(|l| l.starts_with("image")).unwrap().to_string()
    };
    assert!(line(&a).starts_with("image 640x360") && line(&a).ends_with(" \"main menu glow\""), "{}", line(&a));
    assert!(line(&c).starts_with("image 800x600"));
    let path = media_path(&line(&b));
    assert!(line(&a).contains(&path), "identical files share one copy");
    assert_eq!(fs::read(path).unwrap().last(), Some(&1));

    assert!(e.ok(&["find", "glow"]).starts_with(&a), "captions are searchable");
    assert_eq!(e.ok(&["find", "--media", "image"]).lines().count(), 3);
    assert_eq!(e.ok(&["find", "--media", "video"]), "none");
    assert_eq!(e.ok(&["find", "-s", "menu"]).lines().count(), 2);

    fs::write(e.repo.join("key.png"), "SECRET=1").unwrap();
    assert!(e.err(&["add", "x", "-m", "key.png"]).contains("not an image"));
    assert!(e.err(&["add", "x", "-m", "gone.png"]).contains("media not found"));
    assert_eq!(e.ok(&["find"]).lines().count(), 3, "failed adds leave no entry");
}

#[test]
fn find_filters() {
    let e = Env::with_commit();
    let a = e.ok(&["add", "Inventory drag-drop works", "-k", "milestone", "-t", "UI/Inventory", "-b", "uses pointer events"]);
    let b = e.ok(&["add", "Boss \"fight\"\ncrash", "-k", "bug", "-t", "combat,uix", "-l", &a]);
    let has = |args: &[&str], id: &str| {
        let out = e.ok(args);
        assert!(out.lines().count() == 1 && out.starts_with(id), "{args:?}: {out}");
    };
    has(&["find", "inv"], &a);
    has(&["find", "drag-drop", "works"], &a);
    has(&["find", "pointer"], &a);
    has(&["find", "-t", "ui"], &a); // not "uix"
    has(&["find", "-k", "bug"], &b);
    assert_eq!(e.ok(&["find", "--since", "1h"]).lines().count(), 2);
    assert_eq!(e.ok(&["find", "--since", "2099-01-01"]), "none");
    for q in ["\"", "a OR", "title:x", "NEAR(", "*", "' --"] {
        e.ok(&["find", q]); // FTS syntax in user text is not an error
    }
    let one = e.ok(&["find", "-n", "1"]);
    assert!(one.starts_with(&b) && one.ends_with("\n(more)"), "{one}");
    assert!(one.contains("\"Boss \"fight\" crash\""), "title stays on one line: {one}");
    assert!(e.ok(&["get", &b]).contains(&format!("link: {a}")));

    assert!(e.err(&["add", "x", "-k", "oops"]).contains("milestone|"));
    assert!(e.err(&["add", "x", "-l", "zzzz9"]).contains("link"));
    assert!(e.err(&["add", &"x".repeat(201)]).contains("max 200"));
    assert!(e.err(&["find", "--since", "soon"]).contains("7d"));
    assert!(e.err(&["get", "nope"]).contains("no entry"));
}

#[test]
fn unreachable_daemon_queues_and_later_ingests_with_original_context() {
    let e = Env::with_commit();
    fs::create_dir_all(&e.home).unwrap();
    // Holding the lock keeps any daemon from starting.
    let lock = fs::File::create(e.home.join("daemon.lock")).unwrap();
    lock.lock().unwrap();
    png(&e.repo.join("s.png"), 10, 20, 7);
    assert_eq!(e.ok(&["add", "offline", "-m", "s.png"]), "queued");
    fs::remove_file(e.repo.join("s.png")).unwrap();
    git(&e.repo, &["checkout", "-q", "-b", "later"]);
    drop(lock);

    let t = Instant::now();
    let line = loop {
        let out = e.ok(&["find"]);
        if out != "none" || t.elapsed() > Duration::from_secs(10) {
            break out;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    assert!(line.contains("\"offline\" +1"), "{line}");
    let full = e.ok(&["get", line.split(' ').next().unwrap()]);
    assert!(full.contains("branch: main") && full.contains("10x20"), "{full}");
    e.ok(&["stop"]); // stop waits for the drain
    assert_eq!(fs::read_dir(e.home.join("spool")).unwrap().count(), 0);
}

#[test]
fn http_door() {
    let e = Env::with_commit();
    e.ok(&["find"]);
    let url = |r: &str| format!("http://127.0.0.1:{}/{r}", e.port());
    let body = |extra: &str| format!(r#"{{"cwd":{:?},"title":"via http"{extra}}}"#, e.repo.to_str().unwrap());
    let send = |req: ureq::Request, b: &str| match req.set("content-type", "application/json").send_string(b) {
        Ok(r) | Err(ureq::Error::Status(_, r)) => (r.status(), r.into_string().unwrap()),
        Err(e) => panic!("{e}"),
    };
    let key = r#","key":"k1","agent":"qwen""#;
    let first = send(ureq::post(&url("add")), &body(key));
    assert_eq!(first.0, 200, "{}", first.1);
    assert_eq!(send(ureq::post(&url("add")), &body(key)), first, "a retry returns the same id");
    assert_eq!(e.ok(&["find", "--agent", "qwen"]).lines().count(), 1);

    let (s, m) = send(ureq::post(&url("add")), &body(r#","titel":"x""#));
    assert!(s == 400 && m.contains("titel"), "{s} {m}");
    assert_eq!(send(ureq::post(&url("add")).set("origin", "https://evil.example"), &body("")).0, 403);
    assert_eq!(send(ureq::post(&url("add")).set("host", "evil.example"), &body("")).0, 403);
    assert_eq!(e.ok(&["find"]).lines().count(), 1);
}

/// A body that arrives after the headers must not turn the error text into a connection reset.
#[test]
fn rejection_reaches_a_slow_sender() {
    use std::io::{Read, Write};
    let e = Env::with_commit();
    e.ok(&["find"]);
    for (extra, status) in [("Origin: https://evil.example\r\n", "403"), ("Content-Type: text/plain\r\n", "400")] {
        let mut s = std::net::TcpStream::connect(("127.0.0.1", e.port() as u16)).unwrap();
        let body = "x".repeat(50_000);
        write!(s, "POST /add HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n{extra}Content-Length: 50000\r\n\r\n").unwrap();
        for part in [&body[..25_000], &body[25_000..]] {
            std::thread::sleep(Duration::from_millis(50));
            s.write_all(part.as_bytes()).unwrap();
        }
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        assert!(out.starts_with(&format!("HTTP/1.1 {status}")), "{out}");
    }
}

fn ffmpeg(dir: &Path, args: &[&str]) {
    let o = Command::new("ffmpeg").args(["-nostdin", "-v", "error", "-y"]).args(args).current_dir(dir).output();
    let o = o.expect("these tests need ffmpeg on PATH");
    assert!(o.status.success(), "ffmpeg {args:?}: {}", String::from_utf8_lossy(&o.stderr));
}

impl Env {
    fn wait_previews(&self) {
        let t = Instant::now();
        while !self.ok(&["status"]).contains("waiting: 0") {
            assert!(t.elapsed() < Duration::from_secs(60), "previews never finished");
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn files(&self, sub: &str) -> Vec<String> {
        fn walk(p: &Path, out: &mut Vec<String>) {
            for e in fs::read_dir(p).into_iter().flatten().flatten() {
                if e.path().is_dir() { walk(&e.path(), out) } else { out.push(e.path().display().to_string()) }
            }
        }
        let mut out = vec![];
        for p in fs::read_dir(self.home.join("projects")).unwrap().flatten() {
            walk(&p.path().join(sub), &mut out);
        }
        out.sort();
        out
    }

    fn preview(&self, hash: &str, suffix: &str) -> Option<PathBuf> {
        self.files("thumbs").into_iter().find(|f| f.contains(hash) && f.ends_with(suffix)).map(PathBuf::from)
    }

    /// (first media line, content hash)
    fn media(&self, id: &str) -> (String, String) {
        let out = self.ok(&["get", id, "--full"]);
        let line = out.lines().find(|l| ["image", "video", "audio"].iter().any(|k| l.starts_with(k))).unwrap();
        let stem = Path::new(&media_path(line)).file_stem().unwrap().to_str().unwrap().to_string();
        (line.to_string(), stem)
    }
}

#[test]
fn image_previews() {
    let e = Env::with_commit();
    ffmpeg(&e.repo, &["-f", "lavfi", "-i", "testsrc2=s=1920x1080", "-frames:v", "1", "big.png"]);
    ffmpeg(&e.repo, &["-f", "lavfi", "-i", "testsrc2=s=200x100", "-frames:v", "1", "small.png"]);
    ffmpeg(&e.repo, &["-f", "lavfi", "-i", "testsrc2=s=800x400", "-frames:v", "1", "flat.jpg"]);
    // Phone photo: pixels lie on their side, EXIF orientation 6 turns them upright.
    let jpg = fs::read(e.repo.join("flat.jpg")).unwrap();
    let exif = b"\xff\xe1\x00\x22Exif\0\0MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0";
    fs::write(e.repo.join("phone.jpg"), [&jpg[..2], exif, &jpg[2..]].concat()).unwrap();
    png(&e.repo.join("broken.png"), 640, 360, 1);
    fs::write(e.repo.join("logo.svg"), r#"<?xml version="1.0"?><svg xmlns="x" viewBox="0 0 120 40"><g/></svg>"#).unwrap();
    let ids: Vec<String> = ["big.png", "small.png", "phone.jpg", "broken.png", "logo.svg"]
        .iter()
        .map(|f| e.ok(&["add", f, "-m", f]))
        .collect();
    e.wait_previews();

    let (line, big) = e.media(&ids[0]);
    assert!(line.starts_with("image 1920x1080: "), "{line}");
    for (s, w, h) in [("-256.webp", 256, 144), ("-512.webp", 512, 288), ("-1600.webp", 1600, 900)] {
        let p = e.preview(&big, s).unwrap();
        assert_eq!(image::image_dimensions(&p).unwrap(), (w, h), "{s}");
    }
    assert!(media_path(&e.ok(&["get", &ids[0]])).ends_with("-512.webp"), "agents get the cheap one");

    let (_, small) = e.media(&ids[1]);
    assert_eq!(image::image_dimensions(e.preview(&small, "-256.webp").unwrap()).unwrap(), (200, 100));
    assert!(e.preview(&small, "-512.webp").is_none());

    let (line, phone) = e.media(&ids[2]);
    assert!(line.starts_with("image 400x800: "), "{line}");
    assert_eq!(image::image_dimensions(e.preview(&phone, "-512.webp").unwrap()).unwrap(), (256, 512));

    assert!(e.media(&ids[3]).0.contains("(no preview: "), "{}", e.media(&ids[3]).0);
    assert!(e.media(&ids[4]).0.starts_with("image 120x40: "));
    assert!(e.files("tmp").is_empty(), "{:?}", e.files("tmp"));
}

#[test]
fn video_and_audio_previews() {
    let e = Env::with_commit();
    let tone = ["-f", "lavfi", "-i", "sine=440:d=6"];
    let pic = ["-f", "lavfi", "-i", "testsrc2=s=1280x720:r=30:d=6"];
    ffmpeg(&e.repo, &[&pic[..], &tone, &["-pix_fmt", "yuv420p", "clip.mp4"]].concat());
    ffmpeg(&e.repo, &["-f", "lavfi", "-i", "testsrc2=s=361x641:r=10:d=1", "-vf", "format=yuv444p,scale=361:641", "tall.mp4"]);
    ffmpeg(&e.repo, &[&tone[..], &["beep.wav"]].concat());
    ffmpeg(&e.repo, &[&tone[..], &["-c:a", "libopus", "voice.webm"]].concat());
    fs::write(e.repo.join("bad.mp4"), b"\0\0\0\x18ftypmp42\0\0\0\0mp42isomgarbage").unwrap();
    let ids: Vec<String> = ["clip.mp4", "tall.mp4", "beep.wav", "voice.webm", "bad.mp4"]
        .iter()
        .map(|f| e.ok(&["add", f, "-m", f]))
        .collect();
    e.wait_previews();

    let (line, clip) = e.media(&ids[0]);
    assert!(line.starts_with("video 1280x720 6.0s: "), "{line}");
    assert_eq!(image::image_dimensions(e.preview(&clip, "-512.webp").unwrap()).unwrap(), (512, 288));
    assert_eq!(image::image_dimensions(e.preview(&clip, "-sprite.webp").unwrap()).unwrap(), (1280, 90));
    let hover = e.preview(&clip, "-hover.mp4").unwrap();
    let o = Command::new("ffprobe")
        .args(["-v", "error", "-of", "csv=p=0", "-show_entries", "stream=codec_name,width,height:format=duration"])
        .arg(hover)
        .output()
        .unwrap();
    let o = String::from_utf8(o.stdout).unwrap();
    assert!(o.starts_with("h264,512,288") && o.lines().count() == 2, "no sound track: {o}");

    let (line, tall) = e.media(&ids[1]);
    assert!(line.starts_with("video 361x641 1.0s: "), "{line}");
    assert!(e.preview(&tall, "-hover.mp4").is_some(), "odd sizes work");

    for id in &ids[2..4] {
        let (line, hash) = e.media(id);
        assert!(line.starts_with("audio 6.0s: "), "{line}");
        let peaks: Vec<u8> = serde_json::from_slice(&fs::read(e.preview(&hash, "-peaks.json").unwrap()).unwrap()).unwrap();
        assert!((300..=800).contains(&peaks.len()) && peaks.iter().max() > Some(&10), "{peaks:?}");
    }
    assert_eq!(e.ok(&["find", "--media", "audio"]).lines().count(), 2, "sound-only webm counts as audio");
    assert!(e.media(&ids[4]).0.contains("(no preview: "));
    assert!(e.files("tmp").is_empty(), "{:?}", e.files("tmp"));
}

#[test]
fn rm_deletes_only_unshared_media() {
    let e = Env::with_commit();
    png(&e.repo.join("a.png"), 10, 10, 1);
    png(&e.repo.join("b.png"), 10, 10, 2);
    let one = e.ok(&["add", "zebra", "-m", "a.png", "-m", "b.png", "-t", "x"]);
    let two = e.ok(&["add", "keeps a", "-m", "a.png"]);
    e.wait_previews();
    assert_eq!(e.ok(&["rm", &one]), format!("removed {one}, 1 media files"));
    assert_eq!(e.files("media").len(), 1);
    assert!(Path::new(&media_path(&e.media(&two).0)).is_file());
    assert_eq!(e.ok(&["find", "zebra"]), "none");
    assert_eq!(e.ok(&["find", "-t", "x"]), "none");
    assert!(e.err(&["rm", &one]).contains("no entry"));
}

#[test]
fn brief_tracks_open_bugs_and_stays_small() {
    let e = Env::with_commit();
    assert_eq!(e.ok(&["brief"]), "empty timeline");
    let bug = e.ok(&["add", "Boss crash", "-k", "bug"]);
    e.ok(&["add", "Save lost", "-k", "bug"]);
    e.ok(&["add", "Use Rust", "-k", "decision"]);
    assert!(e.ok(&["brief"]).contains("Boss crash"));
    e.ok(&["add", "Boss fixed", "-k", "fix", "-l", &bug]);
    let b = e.ok(&["brief"]);
    assert!(!b.contains("Boss crash") && b.contains("Save lost") && b.contains("Use Rust"), "{b}");
    assert!(b.starts_with("repo: 4 entries") && b.contains("branches: main"), "{b}");
    for i in 0..10 {
        for k in ["bug", "milestone", "decision", "note"] {
            e.ok(&["add", &format!("{i} {}", "long words here ".repeat(12)), "-k", k]);
        }
    }
    let b = e.ok(&["brief"]);
    assert!(b.contains("4 of 11") && b.len() < 1600, "{} chars: {b}", b.len());
}

#[test]
fn git_hook_logs_commits_amends_and_leaves_other_hooks_alone() {
    let e = Env::with_commit();
    let hook = e.repo.join(".git/hooks/post-commit");
    fs::create_dir_all(hook.parent().unwrap()).unwrap();
    let own = "#!/bin/sh\necho ran > own.txt\nexit 0\n";
    fs::write(&hook, own).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    }
    e.ok(&["hook", "install"]);
    e.ok(&["hook", "install"]);
    assert_eq!(fs::read_to_string(&hook).unwrap().matches(" commit ").count(), 1, "installing twice is harmless");

    let commit = |args: &[&str]| {
        let o = Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false"])
            .args(args)
            .current_dir(&e.repo)
            .env("DEVREEL_HOME", &e.home)
            .env("DEVREEL_PORT", "0")
            .env("DEVREEL_AGENT", "codex")
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    };
    fs::write(e.repo.join("f.txt"), "a\nb\n").unwrap();
    git(&e.repo, &["add", "f.txt"]);
    commit(&["commit", "-q", "-m", "Add jump pad", "-m", "Uses new physics layer"]);
    assert!(e.repo.join("own.txt").exists());
    let line = e.ok(&["find", "-k", "commit"]);
    assert!(line.contains("codex commit \"Add jump pad\"") && line.lines().count() == 1, "{line}");
    let id = line.split(' ').next().unwrap();
    let full = e.ok(&["get", id]);
    assert!(full.contains("Uses new physics layer") && full.contains("1 file changed, 2 insertions(+)"), "{full}");

    commit(&["commit", "-q", "--amend", "-m", "Add super jump pad"]);
    let line = e.ok(&["find", "-k", "commit"]);
    assert!(line.starts_with(id) && line.contains("super") && line.lines().count() == 1, "amend updates: {line}");
    e.ok(&["commit"]);
    assert_eq!(e.ok(&["find", "-k", "commit"]).lines().count(), 1, "same commit twice is one entry");

    // A rebase replays commits; they must not show up again.
    commit(&["checkout", "-q", "-b", "side", "HEAD~1"]);
    commit(&["commit", "-q", "--allow-empty", "-m", "side work"]);
    commit(&["rebase", "-q", "main"]);
    assert_eq!(e.ok(&["find", "-k", "commit"]).lines().count(), 2);

    let merge_hook = e.repo.join(".git/hooks/post-merge");
    assert!(fs::read_to_string(&merge_hook).unwrap().contains(" commit --merge "));
    e.ok(&["hook", "uninstall"]);
    assert_eq!(fs::read_to_string(&hook).unwrap(), own);
    assert!(!merge_hook.exists(), "a hook file that held only our line goes away");
    git(&e.repo, &["config", "core.hooksPath", ".husky"]);
    assert!(e.err(&["hook", "install"]).contains("core.hooksPath"));
}

#[test]
fn mcp_stdio_session() {
    use std::io::{BufRead, BufReader, Write};
    let e = Env::with_commit();
    png(&e.repo.join("s.png"), 10, 10, 1);
    let mut c = Command::new(env!("CARGO_BIN_EXE_devreel"))
        .arg("mcp")
        .current_dir(&e.repo)
        .env("DEVREEL_HOME", &e.home)
        .env("DEVREEL_PORT", "0")
        .env_remove("DEVREEL_AGENT")
        .env_remove("CLAUDE_PROJECT_DIR")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut tx = c.stdin.take().unwrap();
    let mut rx = BufReader::new(c.stdout.take().unwrap()).lines();
    let mut n = 0;
    let mut ask = |method: &str, params: serde_json::Value| {
        n += 1;
        writeln!(tx, "{}", serde_json::json!({"jsonrpc": "2.0", "id": n, "method": method, "params": params})).unwrap();
        let v: serde_json::Value = serde_json::from_str(&rx.next().unwrap().unwrap()).unwrap();
        assert_eq!(v["id"], n);
        v
    };
    let init = ask("initialize", serde_json::json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "codex-mcp-client", "version": "1"}}));
    assert_eq!(init["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(ask("tools/list", serde_json::json!({}))["result"]["tools"].as_array().unwrap().len(), 4);
    let mut call = |name: &str, args: serde_json::Value| {
        let v = ask("tools/call", serde_json::json!({"name": name, "arguments": args}));
        (v["result"]["content"][0]["text"].as_str().unwrap_or("").to_string(), v["result"]["isError"] == true)
    };
    let (id, err) = call("log", serde_json::json!({"title": "Menu glow", "kind": "milestone", "tags": ["ui/menu", "fx"], "media": "s.png|warm light"}));
    assert!(!err, "{id}");
    let (found, _) = call("find", serde_json::json!({"text": "warm"}));
    assert!(found.starts_with(&format!("{id} ")) && found.contains("codex milestone fx,ui/menu"), "{found}");
    assert!(call("get", serde_json::json!({"id": id})).0.contains("\"warm light\""));
    assert!(call("brief", serde_json::json!({})).0.contains("Menu glow"));
    let (m, err) = call("log", serde_json::json!({"titel": "x"}));
    assert!(err && m.contains("titel"), "{m}");
    drop(tx);
    assert!(c.wait().unwrap().success(), "ends when the client closes stdin");

    // Same server over HTTP.
    let url = format!("http://127.0.0.1:{}/mcp", e.port());
    let find = serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "find", "arguments": {}}});
    let r = ureq::post(&url).query("cwd", e.repo.to_str().unwrap()).send_json(&find).unwrap();
    assert!(r.into_string().unwrap().contains("Menu glow"));
    assert!(matches!(ureq::post(&url).send_json(&find), Err(ureq::Error::Status(400, _))), "cwd is required");
    let note = serde_json::json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
    assert_eq!(ureq::post(&url).query("cwd", e.repo.to_str().unwrap()).send_json(&note).unwrap().status(), 202);
}

#[test]
fn newer_cli_replaces_an_old_daemon() {
    use std::io::{Read, Write};
    let e = Env::with_commit();
    fs::create_dir_all(&e.home).unwrap();
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let info = e.home.join("daemon.json");
    fs::write(&info, format!(r#"{{"port":{},"pid":1}}"#, l.local_addr().unwrap().port())).unwrap();
    let old = std::thread::spawn(move || {
        for s in l.incoming() {
            let mut s = s.unwrap();
            // Read all of it: closing early resets the connection.
            let mut b = vec![];
            let full = |b: &[u8]| {
                let t = String::from_utf8_lossy(b).to_lowercase();
                let Some((head, body)) = t.split_once("\r\n\r\n") else { return false };
                let len = head.lines().find_map(|l| l.strip_prefix("content-length: ")?.trim().parse().ok());
                body.len() >= len.unwrap_or(0)
            };
            while !full(&b) {
                let mut part = [0; 1024];
                match s.read(&mut part).unwrap() {
                    0 => break,
                    n => b.extend(&part[..n]),
                }
            }
            let stop = b.starts_with(b"POST /stop");
            let (status, text) = if stop { ("200 OK", "") } else { ("404 Not Found", "") };
            write!(s, "HTTP/1.1 {status}\r\nx-devreel: 0.0.1\r\ncontent-length: 0\r\nconnection: close\r\n\r\n{text}").unwrap();
            if stop {
                fs::remove_file(&info).unwrap();
                return;
            }
        }
    });
    assert_eq!(e.ok(&["brief"]), "empty timeline");
    old.join().unwrap();
}

#[test]
fn secrets_are_removed_but_prose_is_not() {
    let gh = format!("ghp_{}", "a1B2".repeat(9));
    for (text, want) in [
        (format!("push failed with {gh}!"), "push failed with [secret]!"),
        ("DB_PASSWORD=hunter22 ok".into(), "DB_PASSWORD=[secret] ok"),
        ("GET /x?api_key=abcdef123&y=1".into(), "GET /x?api_key=[secret]&y=1"),
        ("Token: refreshed on login; task-management-for-everyone-now".into(), "Token: refreshed on login; task-management-for-everyone-now"),
    ] {
        assert_eq!(devreel::scrub(&text), want);
    }
}

#[test]
fn restart_right_after_stop() {
    let e = Env::with_commit();
    for i in 0..15 {
        let t = Instant::now();
        assert_ne!(e.ok(&["add", &format!("n{i}")]), "queued");
        assert!(t.elapsed() < Duration::from_secs(3), "{:?}", t.elapsed());
        e.ok(&["stop"]);
    }
    assert_eq!(e.ok(&["find", "-n", "50"]).lines().count(), 15);
}

fn tree(dir: &Path) -> Vec<(String, String)> {
    let mut out = vec![];
    for f in [".mcp.json", ".codex/config.toml", ".gemini/settings.json", ".cursor/mcp.json", "AGENTS.md", "CLAUDE.md", "GEMINI.md", ".devreel.toml", ".git/hooks/post-commit"] {
        if let Ok(s) = fs::read_to_string(dir.join(f)) {
            out.push((f.into(), s));
        }
    }
    out
}

#[test]
fn init_connects_agents_and_remove_leaves_no_trace() {
    let e = Env::with_commit();
    fs::write(e.repo.join("CLAUDE.md"), "# My rules\n\nTabs.\n").unwrap();
    fs::write(e.repo.join(".mcp.json"), "{\n    \"mcpServers\": {\n        \"mine\": {\"command\": \"x\"}\n    }\n}\n").unwrap();
    fs::create_dir(e.repo.join(".codex")).unwrap();
    fs::write(e.repo.join(".codex/config.toml"), "model = \"m\"\n\n[mcp_servers.mine]\ncommand = \"x\"\n").unwrap();
    let before = tree(&e.repo);

    assert!(e.ok(&["init", "--dry-run"]).contains("would change CLAUDE.md"));
    assert_eq!(tree(&e.repo), before, "a dry run writes nothing");

    let sub = e.repo.join("src");
    fs::create_dir(&sub).unwrap();
    let said = e.ok_in(&sub, &["init"]);
    assert!(said.contains("timeline: http://127.0.0.1:") && !sub.join("AGENTS.md").exists(), "{said}");
    let after = tree(&e.repo);
    let file = |n: &str| after.iter().find(|f| f.0 == n).map(|f| f.1.clone()).unwrap_or_default();
    let mcp: serde_json::Value = serde_json::from_str(&file(".mcp.json")).unwrap();
    assert_eq!((&mcp["mcpServers"]["mine"]["command"], &mcp["mcpServers"]["devreel"]["args"][0]), (&"x".into(), &"mcp".into()));
    assert!(file(".codex/config.toml").starts_with("model = \"m\"") && file(".codex/config.toml").contains("[mcp_servers.devreel]"));
    assert!(file("CLAUDE.md").starts_with("# My rules\n\nTabs.\n\n<!-- devreel:start -->") && file("AGENTS.md").contains("devreel brief"));
    assert!(file(".git/hooks/post-commit").contains(" commit ") && file("GEMINI.md").is_empty() && file(".devreel.toml").is_empty());

    e.ok(&["init"]);
    assert_eq!(tree(&e.repo), after, "a second run changes nothing");
    // The server it wrote is the one that runs.
    let o = Command::new(mcp["mcpServers"]["devreel"]["command"].as_str().unwrap()).arg("--version").output().unwrap();
    assert_eq!(String::from_utf8_lossy(&o.stdout).trim(), concat!("devreel ", env!("CARGO_PKG_VERSION")));

    e.ok(&["init", "--remove"]);
    let norm = |v: &[(String, String)]| v.iter().map(|(n, s)| (n.clone(), s.split_whitespace().collect::<String>())).collect::<Vec<_>>();
    assert_eq!(norm(&tree(&e.repo)), norm(&before));
}

#[test]
fn init_outside_git_keeps_the_timeline_and_odd_files_stop_it() {
    let e = Env::new();
    let id = e.ok(&["add", "before init"]);
    e.ok(&["init", "--for", "codex,gemini"]);
    let names: Vec<String> = tree(&e.repo).into_iter().map(|f| f.0).collect();
    assert_eq!(names, [".codex/config.toml", ".gemini/settings.json", "AGENTS.md", "GEMINI.md", ".devreel.toml"]);
    assert!(e.ok(&["find"]).starts_with(&id), "the pin points at the same timeline");
    let moved = e.repo.with_file_name("moved");
    fs::rename(&e.repo, &moved).unwrap();
    assert!(e.ok_in(&moved, &["find"]).starts_with(&id));
    fs::rename(&moved, &e.repo).unwrap();

    fs::write(e.repo.join(".mcp.json"), "{ // mine\n}").unwrap();
    fs::remove_file(e.repo.join("AGENTS.md")).unwrap();
    assert!(e.err(&["init"]).contains("add this yourself"));
    assert!(!e.repo.join("AGENTS.md").exists(), "nothing half done");
}

#[test]
fn captures_go_straight_into_entries() {
    let e = Env::new();
    assert!(e.err(&["add", "x", "-m", "shot:no window has this name 81723"]).contains(if cfg!(windows) { "no window matches" } else { "Windows only" }));
    assert!(e.err(&["add", "x", "-m", "rec:http://localhost"]).contains("works with windows"));
    assert!(e.err(&["rec", "x", "-d", "500s"]).contains("at most 120"));
    assert_eq!(e.ok(&["find"]), "none");

    fs::write(e.repo.join("page.html"), "<body style='margin:0;background:#f00'><script>setTimeout(()=>document.body.style.background='#00f',300)</script>").unwrap();
    let id = e.ok(&["add", "page", "-m", "shot:page.html", "-c", "blue by now"]);
    let got = e.ok(&["get", &id, "--full"]);
    assert!(got.contains("2880x1800") && got.contains("blue by now"), "{got}");
    let file = media_path(got.lines().find(|l| l.starts_with("image ")).unwrap());
    let px = image::open(&file).unwrap().to_rgb8();
    assert_eq!((px.get_pixel(5, 5).0, px.get_pixel(2879, 1799).0), ([0, 0, 255], [0, 0, 255]));

    let url = format!("http://127.0.0.1:{}/add", e.port());
    let r = ureq::post(&url).send_json(serde_json::json!({"cwd": e.repo, "title": "t", "media": [{"path": "shot:x"}]}));
    let Err(ureq::Error::Status(400, r)) = r else { panic!("{r:?}") };
    assert!(r.into_string().unwrap().contains("not over HTTP"));
}

#[test]
fn recipes_are_written_but_not_over_other_files() {
    let e = Env::new();
    assert!(e.ok(&["recipe", "blender"]).contains("def turntable"));
    e.ok(&["recipe", "unity", "-o", "Assets/Devreel/Devreel.cs"]);
    e.ok(&["recipe", "unity", "-o", "Assets/Devreel/Devreel.cs"]);
    fs::write(e.repo.join("mine.py"), "x = 1").unwrap();
    assert!(e.err(&["recipe", "blender", "-o", "mine.py"]).contains("something else"));
}
