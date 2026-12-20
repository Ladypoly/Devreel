//! `devreel init`: connects the agents of one project. Writes inside the project folder only,
//! keeps what is in those files, and `--remove` takes it out again.

use crate::{Result, bad, client, ctx, hook};
use serde::Serialize;
use serde_json::{Map, Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Copy, PartialEq, clap::ValueEnum)]
pub enum Agent {
    Claude,
    Codex,
    Gemini,
    Cursor,
}

const MD: (&str, &str) = ("<!-- devreel:start -->", "<!-- devreel:end -->");
const TOML: (&str, &str) = (hook::START, hook::END);

const GUIDE: &str = r#"## Project timeline (Devreel)

All agents on this project share one timeline.

- Starting work: run `devreel brief`.
- Log when something visible works, a bug is found or fixed, or a decision is made:
  `devreel add "Door opens with key" -k milestone -t level/cave -s cave-door -m shot.png`
  Kinds: note, milestone, decision, bug, fix, release.
- No picture yet? Devreel takes it: `-m "shot:Window title"`, `-m shot:http://localhost:5173`, `-m "rec:5s Window title"`.
- Use the same `-s` each time you show the same thing; that gives before/after.
- A fix links its bug with `-l <id>`. Git commits log themselves.
- No shell? The MCP server `devreel` has brief, log, find and get."#;

/// One file before and after. `None` = not there.
struct Change {
    path: PathBuf,
    old: Option<String>,
    new: Option<String>,
}

fn read(path: &Path) -> Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(s) => Ok(Some(s)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => bad(format!("{}: {e}", path.display())),
    }
}

/// `body` between marks, in place of an earlier one or at the end. An empty body takes it out.
fn block(old: &str, (start, end): (&str, &str), body: &str) -> String {
    let nl = if old.contains("\r\n") { "\r\n" } else { "\n" };
    let new = if body.is_empty() { String::new() } else { format!("{start}\n{body}\n{end}\n").replace('\n', nl) };
    if let (Some(a), Some(b)) = (old.find(start), old.find(end))
        && a < b
    {
        let rest = &old[b + end.len()..];
        let rest = rest.strip_prefix("\r\n").or(rest.strip_prefix('\n')).unwrap_or(rest);
        let head = if body.is_empty() && rest.trim().is_empty() {
            // The empty line that set the block apart goes too.
            old[..a].strip_suffix(&format!("{nl}{nl}")).map(|h| format!("{h}{nl}")).unwrap_or(old[..a].into())
        } else {
            old[..a].into()
        };
        return format!("{head}{new}{rest}");
    }
    if body.is_empty() {
        return old.into();
    }
    let gap = match old {
        "" => "",
        s if s.ends_with("\n\n") || s.ends_with("\r\n\r\n") => "",
        s if s.ends_with('\n') => nl,
        _ => &format!("{nl}{nl}"),
    };
    format!("{old}{gap}{new}")
}

/// Sets or removes `mcpServers.devreel`, with the file's own indentation and key order.
fn server(path: &Path, old: Option<&str>, entry: Option<Value>) -> Result<Option<String>> {
    let text = old.unwrap_or("").trim_start_matches('\u{feff}');
    if text.trim().is_empty() {
        let Some(e) = entry else { return Ok(old.map(String::from)) };
        return Ok(Some(pretty(&json!({"mcpServers": {"devreel": e}}), "  ")));
    }
    let hand = |why: &str| {
        let e = json!({"command": command(), "args": ["mcp"]});
        bad(format!("{}: {why}. Nothing was changed; add this yourself under \"mcpServers\": \"devreel\": {e}", path.display()))
    };
    let mut v: Value = match serde_json::from_str(text) {
        Ok(v) => v,
        Err(e) => return hand(&format!("not plain JSON ({e})")),
    };
    let Some(top) = v.as_object_mut() else { return hand("not a JSON object") };
    if let Some(e) = entry {
        let Some(all) = top.entry("mcpServers").or_insert_with(|| Map::new().into()).as_object_mut() else {
            return hand("\"mcpServers\" is not an object");
        };
        if all.get("devreel") == Some(&e) {
            return Ok(old.map(String::from));
        }
        all.insert("devreel".into(), e);
    } else {
        let Some(all) = top.get_mut("mcpServers").and_then(Value::as_object_mut) else { return Ok(old.map(String::from)) };
        if all.shift_remove("devreel").is_none() {
            return Ok(old.map(String::from));
        }
        if all.is_empty() {
            top.shift_remove("mcpServers");
        }
        if top.is_empty() {
            return Ok(None);
        }
    }
    let indent = text.lines().find_map(|l| {
        let n = l.len() - l.trim_start().len();
        (n > 0).then(|| &l[..n])
    });
    Ok(Some(pretty(&v, indent.unwrap_or("  "))))
}

fn pretty(v: &Value, indent: &str) -> String {
    let mut out = vec![];
    let fmt = serde_json::ser::PrettyFormatter::with_indent(indent.as_bytes());
    v.serialize(&mut serde_json::Serializer::with_formatter(&mut out, fmt)).unwrap();
    String::from_utf8(out).unwrap() + "\n"
}

/// Is the `devreel` that a shell finds this very program?
fn on_path() -> bool {
    let Ok(me) = std::env::current_exe().and_then(dunce::canonicalize) else { return false };
    let name = if cfg!(windows) { "devreel.exe" } else { "devreel" };
    let first = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).map(|d| d.join(name)).find(|p| p.is_file());
    first.and_then(|p| dunce::canonicalize(p).ok()) == Some(me)
}

fn command() -> String {
    if on_path() {
        return "devreel".into();
    }
    std::env::current_exe().map(|p| p.to_string_lossy().replace('\\', "/")).unwrap_or_else(|_| "devreel".into())
}

pub fn run(home: &Path, cwd: &Path, agents: &[Agent], dry: bool, remove: bool) -> Result<String> {
    // Also refuses the home folder, whose .codex and .gemini belong to the user, not a project.
    let (c, _) = ctx::resolve(cwd, &ctx::load_cache(home))?;
    let root = ctx::root(cwd);
    if std::env::home_dir().and_then(|h| dunce::canonicalize(h).ok()).is_some_and(|h| h == root) {
        return bad("this is your home folder; run devreel init inside a project");
    }
    let has = |p: &str| root.join(p).exists();
    let all = [Agent::Claude, Agent::Codex, Agent::Gemini, Agent::Cursor];
    let agents: Vec<Agent> = if remove {
        all.into()
    } else if agents.is_empty() {
        all.into_iter()
            .filter(|a| match a {
                Agent::Claude | Agent::Codex => true,
                Agent::Gemini => has(".gemini") || has("GEMINI.md"),
                Agent::Cursor => has(".cursor"),
            })
            .collect()
    } else {
        agents.into()
    };

    let mut notes: Vec<String> = vec![];
    let mut changes: Vec<Change> = vec![];
    // Everything is worked out before anything is written.
    let mut json_file = |rel: &str| -> Result<()> {
        let path = root.join(rel);
        let old = read(&path)?;
        let entry = (!remove).then(|| json!({"command": command(), "args": ["mcp"]}));
        let new = server(&path, old.as_deref(), entry)?;
        changes.push(Change { path, old, new });
        Ok(())
    };
    for a in &agents {
        match a {
            Agent::Claude => json_file(".mcp.json")?,
            Agent::Gemini => json_file(".gemini/settings.json")?,
            Agent::Cursor => json_file(".cursor/mcp.json")?,
            Agent::Codex => {}
        }
    }
    let mut text_file = |rel: &str, marks: (&str, &str), body: &str| -> Result<()> {
        let path = root.join(rel);
        let old = read(&path)?;
        let new = block(old.as_deref().unwrap_or(""), marks, if remove { "" } else { body });
        let new = (!new.trim().is_empty() || (old.is_some() && old.as_ref() == Some(&new))).then_some(new);
        changes.push(Change { path, old, new });
        Ok(())
    };
    if agents.contains(&Agent::Codex) {
        let rel = ".codex/config.toml";
        let old = read(&root.join(rel))?.unwrap_or_default();
        if block(&old, TOML, "").contains("[mcp_servers.devreel]") {
            notes.push(format!("{rel} already has its own devreel server, left alone"));
        } else {
            let cmd = serde_json::to_string(&command()).unwrap(); // same quoting rules as TOML here
            text_file(rel, TOML, &format!("[mcp_servers.devreel]\ncommand = {cmd}\nargs = [\"mcp\"]"))?;
        }
    }
    // Codex, Cursor and most others read AGENTS.md.
    text_file("AGENTS.md", MD, GUIDE)?;
    for (agent, file) in [(Agent::Claude, "CLAUDE.md"), (Agent::Gemini, "GEMINI.md")] {
        if !agents.contains(&agent) {
            continue;
        }
        let old = read(&root.join(file))?.unwrap_or_default();
        // A file that pulls in AGENTS.md would show the text twice.
        if remove || !old.contains("@AGENTS.md") && !old.contains("@./AGENTS.md") {
            text_file(file, MD, GUIDE)?;
        }
    }
    let git = ctx::git_dirs_above(&root).is_some();
    if !git && !remove && !has(".devreel.toml") {
        // Without git the id comes from the folder's path; written down, it survives a move.
        changes.push(Change { path: root.join(".devreel.toml"), old: None, new: Some(format!("id = \"{}\"\n", c.project)) });
    }

    let mut out = vec![];
    for ch in changes.iter().filter(|c| c.old != c.new) {
        let rel = ch.path.strip_prefix(&root).unwrap_or(&ch.path).to_string_lossy().replace('\\', "/");
        out.push(match (&ch.old, &ch.new) {
            (None, Some(new)) if dry => format!("would create {rel}:\n{}", new.trim_end()),
            (_, None) if dry => format!("would delete {rel}"),
            (_, Some(_)) if dry => format!("would change {rel}"),
            (None, _) => format!("created {rel}"),
            (_, None) => format!("deleted {rel}"),
            _ => format!("changed {rel}"),
        });
        if dry {
            continue;
        }
        match &ch.new {
            Some(new) => {
                fs::create_dir_all(ch.path.parent().unwrap())?;
                fs::write(&ch.path, new)?;
            }
            None => {
                fs::remove_file(&ch.path)?;
                let dir = ch.path.parent().unwrap();
                if dir != root {
                    let _ = fs::remove_dir(dir); // only if empty
                }
            }
        }
    }
    if git {
        let done = match (dry, remove) {
            (true, false) => Ok("would install git hooks: post-commit, post-merge".into()),
            (true, true) => Ok("would remove git hooks".into()),
            (false, false) => hook::install(&root),
            (false, true) => hook::uninstall(&root).map(|s| format!("git hooks: {s}")),
        };
        // The rest works without them.
        out.push(done.unwrap_or_else(|e| format!("no git hooks: {e}")));
    }
    if remove {
        if has(".devreel.toml") {
            notes.push("kept .devreel.toml: it ties this folder to its timeline".into());
        }
        notes.push("the timeline itself is untouched".into());
    } else {
        if !on_path() {
            notes.push("`devreel` is not on PATH, so agents cannot run it yet and the MCP files hold this PC's path. Install it, then run devreel init again".into());
        }
        if !dry {
            notes.push(format!("timeline: {}", client::open(home, cwd.into(), true)?));
            notes.push("next: restart your agents here; Claude asks once to allow the server, Codex reads it in trusted projects".into());
        }
    }
    out.extend(notes);
    Ok(out.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_come_and_go_without_a_trace() {
        for old in ["", "# Mine\n", "# Mine", "a\r\nb\r\n", "# Mine\n\n"] {
            let with = block(old, MD, GUIDE);
            assert_eq!(with.matches(MD.0).count(), 1);
            assert_eq!(block(&with, MD, GUIDE), with, "twice is the same: {old:?}");
            assert_eq!(block(&with, MD, "").trim_end(), old.trim_end());
        }
        let mid = block("top\n", MD, "x") + "below\n";
        assert_eq!(block(&mid, MD, "y"), mid.replace("\nx\n", "\ny\n"));
        assert!(block(&mid, MD, "").ends_with("below\n"));
    }

    #[test]
    fn json_keeps_order_indent_and_neighbours() {
        let p = Path::new("x.json");
        let old = "{\n\t\"z\": 1,\n\t\"mcpServers\": {\n\t\t\"other\": {}\n\t},\n\t\"a\": [1]\n}\n";
        let e = json!({"command": "devreel", "args": ["mcp"]});
        let with = server(p, Some(old), Some(e.clone())).unwrap().unwrap();
        assert!(with.find("\"z\"") < with.find("\"a\"") && with.contains("\n\t\t\"other\": {}"), "{with}");
        assert_eq!(server(p, Some(&with), Some(e.clone())).unwrap().unwrap(), with);
        let back = server(p, Some(&with), None).unwrap().unwrap();
        assert_eq!(serde_json::from_str::<Value>(&back).unwrap(), serde_json::from_str::<Value>(old).unwrap());
        let only = server(p, None, Some(e.clone())).unwrap();
        assert_eq!(server(p, only.as_deref(), None).unwrap(), None, "a file that was ours goes");
        for odd in ["{ // note\n}", "[]", "{\"mcpServers\": 1}"] {
            assert!(server(p, Some(odd), Some(e.clone())).is_err(), "{odd}");
        }
    }
}
