//! The HTTP side of the timeline page, against the real binary.

use serde_json::Value;
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::TcpStream,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

struct Env {
    _tmp: tempfile::TempDir,
    home: PathBuf,
    repo: PathBuf,
}

impl Env {
    /// Pinned to the project id "game".
    fn new() -> Env {
        let tmp = tempfile::tempdir().unwrap();
        let (home, repo) = (tmp.path().join("home"), tmp.path().join("repo"));
        fs::create_dir_all(&repo).unwrap();
        fs::write(repo.join(".devreel.toml"), "id = \"game\"\n").unwrap();
        Env { _tmp: tmp, home, repo }
    }

    fn ok(&self, args: &[&str]) -> String {
        let o = Command::new(env!("CARGO_BIN_EXE_devreel"))
            .args(args)
            .current_dir(&self.repo)
            .env("DEVREEL_HOME", &self.home)
            .env("DEVREEL_PORT", "0")
            .env("DEVREEL_AGENT", "claude")
            .output()
            .unwrap();
        assert!(o.status.success(), "{args:?}: {}", String::from_utf8_lossy(&o.stderr));
        String::from_utf8(o.stdout).unwrap().trim().to_string()
    }

    fn port(&self) -> u16 {
        let v: Value = serde_json::from_slice(&fs::read(self.home.join("daemon.json")).unwrap()).unwrap();
        v["port"].as_u64().unwrap() as u16
    }

    fn get(&self, path: &str, headers: &[(&str, &str)]) -> ureq::Response {
        let mut r = ureq::get(&format!("http://127.0.0.1:{}{path}", self.port()));
        for (k, v) in headers {
            r = r.set(k, v);
        }
        match r.call() {
            Ok(r) | Err(ureq::Error::Status(_, r)) => r,
            Err(e) => panic!("{path}: {e}"),
        }
    }

    fn json(&self, path: &str) -> Value {
        let r = self.get(path, &[]);
        assert_eq!(r.status(), 200, "{path}");
        serde_json::from_str(&r.into_string().unwrap()).unwrap()
    }

    fn wait_previews(&self) {
        let t = Instant::now();
        while !self.ok(&["status"]).contains("waiting: 0") {
            assert!(t.elapsed() < Duration::from_secs(60), "previews never finished");
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = Command::new(env!("CARGO_BIN_EXE_devreel")).arg("stop").env("DEVREEL_HOME", &self.home).output();
    }
}

fn ffmpeg(dir: &Path, args: &[&str]) {
    let o = Command::new("ffmpeg").args(["-nostdin", "-v", "error", "-y"]).args(args).current_dir(dir).output();
    let o = o.expect("these tests need ffmpeg on PATH");
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
}

#[test]
fn index_items_entry_and_facets_agree() {
    let e = Env::new();
    ffmpeg(&e.repo, &["-f", "lavfi", "-i", "testsrc=s=800x400", "-frames:v", "1", "a.png"]);
    let bug = e.ok(&["add", "Door crash", "-k", "bug", "-t", "engine"]);
    let shot = e.ok(&["add", "Wide shot", "-k", "milestone", "-t", "art/cave", "-m", "a.png", "-l", &bug]);
    e.ok(&["add", "plain"]);
    e.wait_previews();

    let ix = e.json("/api/index?p=game");
    assert_eq!(ix["s"].as_array().unwrap().len(), 3);
    assert_eq!(ix["days"][0][1], 3, "{ix}");
    // Newest first: shape, type and kind of each entry line up.
    assert_eq!((&ix["t"], &ix["k"], &ix["r"][1]), (&"nin".into(), &"nmb".into(), &200.into()), "{ix}");

    let seqs: Vec<String> = ix["s"].as_array().unwrap().iter().map(|s| s.to_string()).collect();
    let items = e.json(&format!("/api/items?p=game&s={},999,x", seqs.join(",")));
    assert_eq!(items.as_array().unwrap().len(), 3, "unknown numbers are skipped");
    let wide = items.as_array().unwrap().iter().find(|i| i["id"] == shot.as_str()).unwrap();
    assert_eq!((&wide["m"]["w"], &wide["m"]["state"], &wide["n"]), (&800.into(), &1.into(), &1.into()), "{wide}");

    let full = e.json(&format!("/api/entry?p=game&id={shot}"));
    assert_eq!(full["links"][0]["title"], "Door crash", "{full}");
    assert_eq!(e.json(&format!("/api/entry?p=game&id={bug}"))["backlinks"][0]["target"], shot.as_str());

    let count = |q: &str| e.json(&format!("/api/index?p=game&{q}"))["s"].as_array().unwrap().len();
    assert_eq!((count("kind=bug"), count("text=wide"), count("media=image"), count("tag=art"), count("agent=codex")), (1, 1, 1, 1, 0));
    assert_eq!(e.get("/api/index?p=game&kind=nope", &[]).status(), 400);
    assert_eq!(e.json("/api/facets?p=game")["kind"].as_array().unwrap().len(), 3);
    let p = e.json("/api/projects");
    assert_eq!((&p[0]["id"], &p[0]["entries"]), (&"game".into(), &3.into()));
}

#[test]
fn media_supports_seeking_and_caching() {
    let e = Env::new();
    ffmpeg(&e.repo, &["-f", "lavfi", "-i", "testsrc=s=640x360:d=2", "-pix_fmt", "yuv420p", "v.mp4"]);
    let id = e.ok(&["add", "clip", "-m", "v.mp4"]);
    e.wait_previews();
    let hash = e.json(&format!("/api/entry?p=game&id={id}"))["media"][0]["hash"].as_str().unwrap().to_string();
    let original = fs::read(e.repo.join("v.mp4")).unwrap();

    let r = e.get(&format!("/media/game/{hash}"), &[("range", "bytes=100-199")]);
    assert_eq!((r.status(), r.header("content-type")), (206, Some("video/mp4")));
    assert_eq!(r.header("content-range").unwrap(), format!("bytes 100-199/{}", original.len()));
    let mut part = vec![];
    r.into_reader().read_to_end(&mut part).unwrap();
    assert_eq!(part, original[100..200]);

    for (kind, mime) in [("512.webp", "image/webp"), ("hover.mp4", "video/mp4"), ("sprite.webp", "image/webp")] {
        let r = e.get(&format!("/thumb/game/{hash}-{kind}"), &[]);
        assert_eq!((r.status(), r.header("content-type")), (200, Some(mime)), "{kind}");
        assert!(r.header("cache-control").unwrap().contains("immutable"));
    }
    // A preview that is not there yet must not be remembered as missing.
    let r = e.get(&format!("/thumb/game/{}-512.webp", "0".repeat(32)), &[]);
    assert_eq!((r.status(), r.header("cache-control")), (404, Some("no-store")));
}

#[test]
fn other_sites_and_odd_paths_get_nothing() {
    let e = Env::new();
    e.ok(&["add", "secret plans"]);
    let host = format!("127.0.0.1:{}", e.port());
    let own = format!("http://{host}");
    let status = |path: &str, h: &[(&str, &str)]| e.get(path, h).status();

    assert_eq!(status("/api/index?p=game", &[("origin", &own), ("sec-fetch-site", "same-origin")]), 200);
    assert_eq!(status("/", &[("sec-fetch-site", "cross-site"), ("sec-fetch-mode", "navigate")]), 200, "a link to the page");
    for h in [
        [("sec-fetch-site", "cross-site"), ("sec-fetch-mode", "no-cors")],
        [("sec-fetch-site", "same-site"), ("sec-fetch-mode", "cors")],
        [("origin", "https://evil.example"), ("accept", "*/*")],
        [("host", "evil.example"), ("accept", "*/*")],
    ] {
        assert_eq!(status("/api/index?p=game", &h), 403, "{h:?}");
        assert_eq!(status("/api/events", &h), 403, "{h:?}");
    }
    let page = e.get("/", &[]);
    assert!(page.header("content-security-policy").unwrap().contains("default-src 'self'"));
    assert!(page.into_string().unwrap().contains("/assets/index-"), "ui/dist must hold a real build");

    for p in ["..%2F..%2Fgame", "..", "C:%5CWindows", "nope", ""] {
        assert_eq!(status(&format!("/api/index?p={p}"), &[]), 400, "{p}");
        assert_ne!(status(&format!("/thumb/{p}/{}-256.webp", "0".repeat(32)), &[]), 200, "{p}");
    }
    for f in ["..%2Fdevreel.db", "devreel.db", "..%5Cdevreel.db", "x-256.webp"] {
        assert_eq!(status(&format!("/thumb/game/{f}"), &[]), 404, "{f}");
        assert_eq!(status(&format!("/media/game/{f}"), &[]), 404, "{f}");
        assert_eq!(status(&format!("/assets/{f}"), &[]), 404, "{f}");
    }
    assert!(!e.home.join("projects/nope").exists(), "reading must not create projects");
}

fn raw_get(port: u16, path: &str) -> TcpStream {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    write!(s, "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n").unwrap();
    s
}

#[test]
fn pages_hear_of_changes_and_do_not_block_stop() {
    let e = Env::new();
    // Larger than any socket buffer, so the second connection below stays half sent.
    let mut wav = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
    wav.resize(60_000_000, 0);
    fs::write(e.repo.join("big.wav"), wav).unwrap();
    let id = e.ok(&["add", "long recording", "-m", "big.wav"]);
    e.wait_previews();
    let hash = e.json(&format!("/api/entry?p=game&id={id}"))["media"][0]["hash"].as_str().unwrap().to_string();

    let mut events = BufReader::new(raw_get(e.port(), "/api/events")).lines();
    assert!(events.next().unwrap().unwrap().contains("200"));
    while !events.next().unwrap().unwrap().is_empty() {}
    let t = Instant::now();
    e.ok(&["add", "new"]);
    let got = events.by_ref().map(|l| l.unwrap()).find(|l| l.starts_with("data:")).unwrap();
    assert!(got.contains(r#""p":"game""#), "{got}");
    assert!(t.elapsed() < Duration::from_secs(2));

    // A paused player: asked for the file, reads no further.
    let mut paused = raw_get(e.port(), &format!("/media/game/{hash}"));
    paused.read_exact(&mut [0; 1000]).unwrap();
    let t = Instant::now();
    e.ok(&["stop"]);
    while e.home.join("daemon.json").exists() {
        assert!(t.elapsed() < Duration::from_secs(8), "an open page keeps the daemon alive");
        std::thread::sleep(Duration::from_millis(20));
    }
    e.ok(&["add", "starts again"]);
    assert_eq!(e.ok(&["find"]).lines().count(), 3);
}

#[test]
fn open_prints_the_page_of_this_project() {
    let e = Env::new();
    let url = e.ok(&["open", "--print"]);
    assert_eq!(url, format!("http://127.0.0.1:{}/?p=game", e.port()));
}

#[test]
fn lanes_follow_real_branches_and_merges() {
    let e = Env::new();
    let git = |args: &[&str]| {
        let o = Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false"])
            .args(args)
            .current_dir(&e.repo)
            .env("DEVREEL_HOME", &e.home)
            .env("DEVREEL_PORT", "0")
            .env("DEVREEL_AGENT", "codex")
            .output()
            .unwrap();
        assert!(o.status.success(), "{args:?}: {}", String::from_utf8_lossy(&o.stderr));
    };
    let commit = |title: &str| git(&["commit", "-q", "--allow-empty", "-m", title]);
    git(&["init", "-q", "-b", "main"]);
    e.ok(&["hook", "install"]);
    commit("start"); // 7
    git(&["switch", "-q", "-c", "feat/boats"]);
    commit("boat"); // 6
    git(&["switch", "-q", "main"]);
    commit("docks"); // 5
    git(&["merge", "-q", "--no-ff", "-m", "bring boats in", "feat/boats"]); // 4
    git(&["switch", "-q", "-c", "fix/oars"]);
    commit("oars"); // 3
    git(&["switch", "-q", "main"]);
    git(&["merge", "-q", "--ff-only", "fix/oars"]); // nothing new to log
    commit("after"); // 2
    git(&["switch", "-q", "-c", "feat/sails"]);
    e.ok(&["add", "only a note"]); // 1
    git(&["switch", "-q", "main"]);
    e.ok(&["add", "note on main"]); // 0

    let ix = e.json("/api/index?p=game&lanes=branch");
    let names: Vec<&str> = ix["lanes"].as_array().unwrap().iter().map(|l| l["name"].as_str().unwrap()).collect();
    let of: Vec<&str> = ix["l"].as_array().unwrap().iter().map(|l| names[l.as_u64().unwrap() as usize]).collect();
    assert_eq!(of, ["main", "feat/sails", "main", "fix/oars", "main", "main", "feat/boats", "main"], "{ix}");
    assert_eq!(names[ix["trunk"].as_u64().unwrap() as usize], "main");
    let lane = |n: &str| ix["lanes"].as_array().unwrap().iter().find(|l| l["name"] == n).unwrap().clone();
    assert_eq!((&lane("main")["fork"], &lane("feat/boats")["fork"]), (&Value::Null, &7.into()), "{ix}");
    assert_eq!((&lane("fix/oars")["fork"], &lane("feat/sails")["fork"]), (&4.into(), &2.into()), "{ix}");
    // The merge commit, and the fast-forward seen from the next commit.
    assert_eq!(ix["merges"], serde_json::json!([[2, 3], [4, 6]]), "{ix}");

    // Colours belong to branches, so a filter changes none.
    let some = e.json("/api/index?p=game&lanes=branch&branch=fix/oars");
    assert_eq!((&some["lanes"][0]["c"], &some["l"]), (&lane("fix/oars")["c"], &serde_json::json!([0])));
    let agents = e.json("/api/index?p=game&lanes=agent");
    assert_eq!((agents["lanes"].as_array().unwrap().len(), &agents["trunk"]), (2, &Value::Null), "{agents}");
    assert!(e.json("/api/index?p=game")["l"].is_null(), "the timeline does not pay for lanes");
    assert_eq!(e.get("/api/index?p=game&lanes=nope", &[]).status(), 400);
}

#[test]
fn tree_counts_an_entry_once_per_level() {
    let e = Env::new();
    ffmpeg(&e.repo, &["-f", "lavfi", "-i", "testsrc=s=320x200", "-frames:v", "1", "a.png"]);
    e.ok(&["add", "both", "-t", "ui/menu,ui/map", "-m", "a.png"]);
    let bug = e.ok(&["add", "broken", "-k", "bug", "-t", "ui/menu"]);
    e.ok(&["add", "other bug", "-k", "bug", "-t", "ui"]);
    e.ok(&["add", "lookalike", "-t", "ui-kit"]);
    e.ok(&["add", "loose"]);
    e.wait_previews();

    let tree = |q: &str| e.json(&format!("/api/tree?p=game{q}"));
    let node = |t: &Value, name: &str| t["nodes"].as_array().unwrap().iter().find(|n| n["t"] == name).cloned();
    let t = tree("");
    let n = |name: &str| node(&t, name).unwrap();
    assert_eq!((&n("ui")["n"], &n("ui/menu")["n"], &n("ui/map")["n"]), (&3.into(), &2.into(), &1.into()), "{t}");
    assert_eq!((&n("ui-kit")["n"], &n("")["n"], &n("ui")["bugs"]), (&1.into(), &1.into(), &2.into()), "{t}");
    let shots = n("ui/map")["s"].as_array().unwrap().len();
    assert_eq!((shots, n("ui-kit")["s"].as_array().unwrap().len()), (1, 0), "{t}");
    let sum: u64 = n("ui")["spark"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).sum();
    assert_eq!(sum, 3);

    e.ok(&["add", "repaired", "-k", "fix", "-l", &bug]);
    assert_eq!(node(&tree(""), "ui").unwrap()["bugs"], 1);
    let only = tree("&kind=bug");
    assert_eq!((&node(&only, "ui").unwrap()["n"], node(&only, "ui/map")), (&2.into(), None));
    assert_eq!(tree("&text=zzzz")["nodes"], serde_json::json!([]));
}

#[test]
fn versions_of_a_subject_come_oldest_first() {
    let e = Env::new();
    ffmpeg(&e.repo, &["-f", "lavfi", "-i", "testsrc=s=320x200", "-frames:v", "1", "a.png"]);
    ffmpeg(&e.repo, &["-f", "lavfi", "-i", "smptebars=s=320x200", "-frames:v", "1", "b.png"]);
    let old = e.ok(&["add", "grey", "--subject", "cave", "-m", "a.png"]);
    e.ok(&["add", "words only", "--subject", "cave"]);
    e.ok(&["add", "other", "--subject", "menu", "-m", "a.png"]);
    let new = e.ok(&["add", "lit", "--subject", "cave", "-m", "b.png"]);
    e.wait_previews();
    let v = e.json("/api/versions?p=game&subject=cave");
    let ids: Vec<&str> = v.as_array().unwrap().iter().map(|i| i["id"].as_str().unwrap()).collect();
    assert_eq!(ids, [old.as_str(), new.as_str()], "{v}");
    assert_eq!(e.json("/api/versions?p=game&subject=nope"), serde_json::json!([]));
}

#[test]
fn story_page_runs_no_foreign_code() {
    let e = Env::new();
    ffmpeg(&e.repo, &["-f", "lavfi", "-i", "testsrc=s=640x360", "-frames:v", "1", "a.png"]);
    let evil = "<script>alert(1)</script>";
    e.ok(&["add", &format!("First {evil}"), "-k", "milestone", "-m", "a.png", "--body", "<img src=x onerror=alert(2)> [go](javascript:alert(3)) ![t](http://evil.test/a.png) **bold**"]);
    e.ok(&["add", "pick", "-k", "decision", "--body", evil]);
    e.wait_previews();

    let r = e.get("/story?p=game", &[]);
    let csp = r.header("content-security-policy").unwrap().to_string();
    let page = r.into_string().unwrap();
    let nonce = csp.split("'nonce-").nth(1).unwrap().split('\'').next().unwrap().to_string();
    assert!(!csp.split(';').any(|d| d.contains("script-src") && d.contains("unsafe-inline")), "{csp}");
    assert_eq!(page.matches("<script").count(), page.matches(&format!("<script nonce=\"{nonce}\"")).count());
    for bad in ["<script>alert", "<img src=x", "javascript:", "evil.test"] {
        assert!(!page.contains(bad), "{bad} got through");
    }
    assert!(page.contains("<strong>bold</strong>") && page.contains("First &lt;script&gt;"));
    let again = e.get("/story?p=game", &[]).header("content-security-policy").unwrap().to_string();
    assert_ne!(csp, again, "a nonce is used once");
    assert_eq!(e.get("/story?p=nope", &[]).status(), 400);
    assert_eq!(e.get("/story?p=game&by=never", &[]).status(), 400);
}

#[test]
fn story_file_is_complete_and_overwrites_only_stories() {
    let e = Env::new();
    ffmpeg(&e.repo, &["-f", "lavfi", "-i", "testsrc=s=640x360", "-frames:v", "1", "a.png"]);
    e.ok(&["add", "One", "-k", "milestone", "-m", "a.png"]);
    e.ok(&["add", "Two", "-k", "milestone", "-t", "art"]);
    e.wait_previews();

    assert!(e.ok(&["story"]).contains("2 chapters"));
    let file = e.repo.join("story.html");
    let html = fs::read_to_string(&file).unwrap();
    assert!(html.contains("data:image/webp;base64,") && html.contains("data:font/woff2;base64,"));
    for outside in ["src=\"/", "url(/", "src=\"http", "href=\"/"] {
        assert!(!html.contains(outside), "{outside} needs the server");
    }
    assert!(e.ok(&["story", "--title", "Devlog", "-t", "art"]).contains("1 chapter"), "its own file may be replaced");
    let html = fs::read_to_string(&file).unwrap();
    assert!(html.contains("Devlog") && html.contains("Two") && !html.contains("One<"));

    fs::write(e.repo.join("mine.html"), "my notes").unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_devreel"))
        .args(["story", "-o", "mine.html"])
        .current_dir(&e.repo)
        .env("DEVREEL_HOME", &e.home)
        .env("DEVREEL_PORT", "0")
        .output()
        .unwrap();
    assert!(!o.status.success());
    assert_eq!(fs::read_to_string(e.repo.join("mine.html")).unwrap(), "my notes");
}
