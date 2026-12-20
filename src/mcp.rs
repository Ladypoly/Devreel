//! MCP over stdio (`devreel mcp`) and HTTP (`POST /mcp?cwd=...&agent=...`).
//! Every agent pays for the tool list in every session, so it stays tiny.

use crate::{AddReq, BriefReq, Error, FindReq, GetReq, MediaReq, Result, bad, capture, client, ctx};
use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};
use std::{
    io::{BufRead, Write},
    path::{Path, PathBuf},
};

const VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

pub enum Call {
    Add(Box<AddReq>),
    Find(FindReq),
    Get(GetReq),
    Brief(BriefReq),
}

pub struct Session {
    pub cwd: PathBuf,
    pub who: ctx::Who,
}

pub fn tools() -> Value {
    let s = || json!({"type": "string"});
    let d = |t: &str| json!({"type": "string", "description": t});
    let tool = |name: &str, desc: &str, props: Value, req: &[&str]| {
        let mut schema = json!({"type": "object", "properties": props});
        if !req.is_empty() {
            schema["required"] = json!(req);
        }
        json!({"name": name, "description": desc, "inputSchema": schema})
    };
    json!([
        tool(
            "log",
            "Add timeline entry",
            json!({
                "title": s(),
                "kind": {"enum": crate::KINDS.iter().filter(|k| **k != "commit").collect::<Vec<_>>()},
                "tags": d("ui/menu,audio"),
                "media": {"type": "array", "items": s(), "description": "image/video/audio paths, shot:<window title or URL>, rec:5s <window title>; optional |caption"},
                "body": s(),
                "subject": d("stable name of thing shown, for before/after"),
                "links": d("entry ids/URLs; a fix links its bug"),
                "cwd": d("project folder, if not current"),
            }),
            &["title"],
        ),
        tool(
            "find",
            "Search entries",
            json!({
                "text": s(), "kind": s(), "tag": s(), "agent": s(), "branch": s(), "subject": s(),
                "since": d("7d or YYYY-MM-DD"), "limit": {"type": "integer"}, "cwd": s(),
            }),
            &[],
        ),
        tool("get", "Show entry with media paths", json!({"id": s(), "cwd": s()}), &["id"]),
        tool("brief", "Project recap", json!({"cwd": s()}), &[]),
    ])
}

const INSTRUCTIONS: &str = "Shared project timeline. Call brief when starting work. Call log when something \
visible works (attach a screenshot or clip), a bug is found or fixed, or a decision is made.";

/// Weak models mix up "a,b" and ["a","b"]; take both.
fn list<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Vec<String>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Either {
        One(String),
        Many(Vec<String>),
        None(()),
    }
    Ok(match Either::deserialize(d)? {
        Either::One(s) => vec![s],
        Either::Many(v) => v,
        Either::None(()) => vec![],
    })
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct LogArgs {
    title: String,
    kind: Option<String>,
    #[serde(deserialize_with = "list")]
    tags: Vec<String>,
    #[serde(deserialize_with = "list")]
    media: Vec<String>,
    body: Option<String>,
    subject: Option<String>,
    #[serde(deserialize_with = "list")]
    links: Vec<String>,
    cwd: PathBuf,
}

fn parse<T: for<'a> Deserialize<'a>>(v: Value) -> Result<T> {
    serde_json::from_value(v).map_err(|e| Error::Bad(e.to_string()))
}

fn to_call(name: &str, args: Value, s: &Session) -> Result<Option<Call>> {
    let args = if args.is_null() { json!({}) } else { args };
    let cwd = |p: PathBuf| if p.as_os_str().is_empty() { s.cwd.clone() } else { s.cwd.join(p) };
    Ok(Some(match name {
        "log" => {
            let a: LogArgs = parse(args)?;
            let cwd = cwd(a.cwd);
            let media = a
                .media
                .iter()
                .map(|m| {
                    let (path, caption) = m.split_once('|').unwrap_or((m, ""));
                    MediaReq { path: capture::media_path(&cwd, path.trim()), caption: caption.into() }
                })
                .collect();
            Call::Add(Box::new(AddReq {
                title: a.title,
                kind: a.kind,
                tags: a.tags,
                media,
                body: a.body.unwrap_or_default(),
                subject: a.subject,
                links: a.links.iter().flat_map(|l| l.split([',', ' '])).map(String::from).collect(),
                agent: Some(s.who.agent.clone()),
                model: s.who.model.clone(),
                session: s.who.session.clone(),
                cwd,
                ..Default::default()
            }))
        }
        "find" => {
            let mut r: FindReq = parse(args)?;
            r.cwd = cwd(r.cwd);
            Call::Find(r)
        }
        "get" => {
            let mut r: GetReq = parse(args)?;
            r.cwd = cwd(r.cwd);
            Call::Get(r)
        }
        "brief" => {
            let mut r: BriefReq = parse(args)?;
            r.cwd = cwd(r.cwd);
            Call::Brief(r)
        }
        _ => return Ok(None),
    }))
}

/// `None` = nothing to send back (notification, or a reply to us).
pub fn handle(msg: &Value, s: &mut Session, run: &dyn Fn(Call) -> Result<String>) -> Option<Value> {
    let err = |id: &Value, code: i32, m: &str| {
        Some(json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": m}}))
    };
    let Some(method) = msg["method"].as_str() else {
        let is_reply = msg.get("result").is_some() || msg.get("error").is_some();
        return if is_reply { None } else { err(&msg["id"], -32600, "invalid request") };
    };
    let id = msg.get("id")?;
    let p = &msg["params"];
    let result = match method {
        "initialize" => {
            if let Some(name) = p["clientInfo"]["name"].as_str() {
                s.who = ctx::who_for(Some(name));
            }
            let asked = p["protocolVersion"].as_str().unwrap_or("");
            json!({
                "protocolVersion": VERSIONS.iter().find(|v| **v == asked).unwrap_or(&VERSIONS[0]),
                "capabilities": {"tools": {}},
                "serverInfo": {"name": "devreel", "version": env!("CARGO_PKG_VERSION")},
                "instructions": INSTRUCTIONS,
            })
        }
        "ping" => json!({}),
        "tools/list" => json!({"tools": tools()}),
        "tools/call" => {
            let name = p["name"].as_str().unwrap_or("");
            let done = match to_call(name, p["arguments"].clone(), s) {
                Ok(None) => return err(id, -32602, &format!("unknown tool '{name}'")),
                Ok(Some(c)) => run(c),
                Err(e) => Err(e),
            };
            match done {
                Ok(t) => json!({"content": [{"type": "text", "text": t}]}),
                Err(e) => json!({"content": [{"type": "text", "text": e.to_string()}], "isError": true}),
            }
        }
        _ => return err(id, -32601, "method not found"),
    };
    Some(json!({"jsonrpc": "2.0", "id": id, "result": result}))
}

pub fn stdio(home: &Path) -> Result<String> {
    // MCP servers run outside the agent's sandbox, so this also covers `devreel add` calls that
    // Codex makes inside its sandbox, where a daemon could not be started.
    let h = home.to_path_buf();
    std::thread::spawn(move || {
        if let Err(e) = client::ensure(&h) {
            eprintln!("devreel: {e}");
        }
    });
    let cwd = match std::env::var_os("CLAUDE_PROJECT_DIR").map(PathBuf::from) {
        Some(d) if d.is_dir() => d,
        _ => std::env::current_dir()?,
    };
    let mut s = Session { cwd, who: ctx::who() };
    let run = |c: Call| match c {
        Call::Add(r) => client::add(home, *r),
        Call::Find(r) => client::call(home, "/find", &r),
        Call::Get(r) => client::call(home, "/get", &r),
        Call::Brief(r) => client::call(home, "/brief", &r),
    };
    let mut out = std::io::stdout().lock();
    for line in std::io::stdin().lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(m) => handle(&m, &mut s, &run),
            Err(_) => Some(json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": "parse error"}})),
        };
        if let Some(r) = reply {
            writeln!(out, "{r}")?;
            out.flush()?;
        }
    }
    Ok(String::new())
}

/// For `?cwd=` over HTTP: there is no process folder to fall back on.
pub fn http_session(cwd: Option<PathBuf>, agent: Option<String>) -> Result<Session> {
    let cwd = cwd.unwrap_or_default();
    if !cwd.is_absolute() {
        return bad("add ?cwd=<absolute project folder> to the MCP URL");
    }
    Ok(Session { cwd, who: ctx::Who { agent: agent.unwrap_or_else(|| "unknown".into()), model: None, session: None } })
}
