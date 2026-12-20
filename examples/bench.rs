//! cargo run --release --example bench [entries] [folder to keep the db in]

use devreel::{AddReq, FindReq, ctx::Ctx, now_ms, store::Store};
use std::time::Instant;

fn main() {
    let n: i64 = std::env::args().nth(1).map_or(100_000, |a| a.parse().expect("entry count"));
    let tmp = tempfile::tempdir().unwrap();
    let dir = std::env::args().nth(2).map_or(tmp.path().to_path_buf(), Into::into);
    let mut s = Store::open(&dir).unwrap();
    let ctx = Ctx { project: "bench".into(), name: "bench".into(), branch: Some("main".into()), commit: None };
    let words = [
        "inventory", "menu", "boss", "shader", "audio", "login", "camera", "physics", "save", "network", "enemy",
        "lighting", "tooltip", "quest", "dialog", "particle", "terrain", "input", "jump", "score",
    ];
    let kinds = ["note", "milestone", "bug", "fix", "commit"];
    let start = now_ms() - n * 60_000;
    let w = |i: i64, m: i64| words[((i * m + i / 7) % 20) as usize];

    let t = Instant::now();
    for i in 0..n {
        let mut r = AddReq {
            title: format!("{} {} pass {i}", w(i, 3), w(i, 7)),
            body: format!("Changed {} so {} no longer breaks {}.", w(i, 11), w(i, 13), w(i, 17)),
            kind: Some(kinds[(i % 5) as usize].into()),
            tags: vec![format!("{}/{}", w(i, 1), w(i, 9))],
            agent: Some(["claude", "codex", "qwen"][(i % 3) as usize].into()),
            ts: Some(start + i * 60_000),
            ..Default::default()
        };
        r.normalize().unwrap();
        s.add(&r, &ctx).unwrap();
    }
    let secs = t.elapsed().as_secs_f64();
    println!("add: {n} entries, {:.3} ms each", secs * 1000.0 / n as f64);

    let q = |f: fn(&mut FindReq)| {
        let mut r = FindReq::default();
        f(&mut r);
        r
    };
    for (name, r) in [
        ("latest 10", q(|_| {})),
        ("common word", q(|r| r.text = "inventory".into())),
        ("two words", q(|r| r.text = "boss shader".into())),
        ("2-letter prefix", q(|r| r.text = "in".into())),
        ("rare word", q(|r| r.text = "777".into())),
        ("no match", q(|r| r.text = "zzz".into())),
        ("tag parent", q(|r| r.tag = Some("menu".into()))),
        ("word+kind+agent", q(|r| {
            r.text = "menu".into();
            r.kind = Some("bug".into());
            r.agent = Some("codex".into());
        })),
        ("media, none exist", q(|r| r.media = Some("image".into()))),
    ] {
        let mut ms: Vec<f64> = (0..50)
            .map(|_| {
                let t = Instant::now();
                s.find(&r).unwrap();
                t.elapsed().as_secs_f64() * 1000.0
            })
            .collect();
        ms.sort_by(f64::total_cmp);
        println!("find {name:<18} p50 {:>7.2} ms   p95 {:>7.2} ms", ms[25], ms[47]);
    }
}
