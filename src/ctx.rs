//! Works out project, branch, commit and agent so the agent never spends tokens on them.

use crate::{Error, Result, bad};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    env, fs,
    io::IsTerminal,
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Ctx {
    pub project: String,
    pub name: String,
    pub branch: Option<String>,
    pub commit: Option<String>,
}

/// git common dir -> project id. Saves a history walk per call, and keeps the id stable when
/// a repo gets its first commit after its first entry.
pub type PathCache = HashMap<String, String>;

pub fn cache_file(home: &Path) -> PathBuf {
    home.join("paths.json")
}

pub fn load_cache(home: &Path) -> PathCache {
    fs::read(cache_file(home)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// Returns the context plus a cache entry to store, if a new one was computed.
pub fn resolve(cwd: &Path, cache: &PathCache) -> Result<(Ctx, Option<(String, String)>)> {
    if cwd.as_os_str().is_empty() {
        return bad("cwd is required (absolute path of the project folder)");
    }
    if !cwd.is_absolute() {
        return bad("cwd must be an absolute path");
    }
    let cwd = match dunce::canonicalize(cwd) {
        Ok(p) if p.is_dir() => p,
        _ => return bad(format!("cwd is not a folder: {}", cwd.display())),
    };

    // Nearest marker wins: a pin file, else a git repo.
    for dir in cwd.ancestors() {
        let pin = read_pin(&dir.join(".devreel.toml"))?;
        let git = git_dirs(dir);
        if pin.is_none() && git.is_none() {
            continue;
        }
        let (branch, commit) = git_dirs_above(dir).map(|(g, c)| head(&g, &c, dir)).unwrap_or_default();
        if let Some(project) = pin {
            return Ok((Ctx { project, name: folder_name(dir), branch, commit }, None));
        }
        let common = git.unwrap().1;
        // Worktrees share the common dir, so they share the name too.
        let name = match common.file_name() {
            Some(n) if n == ".git" => common.parent().map(folder_name).unwrap_or_default(),
            _ => folder_name(dir),
        };
        let key = common.to_string_lossy().into_owned();
        let (project, fresh) = match cache.get(&key) {
            Some(id) => (id.clone(), None),
            None => {
                let id = root_commit(dir).unwrap_or_else(|| path_id(&common));
                (id.clone(), Some((key, id)))
            }
        };
        return Ok((Ctx { project, name, branch, commit }, fresh));
    }
    // Agent apps may start their tools in C:\\Windows\\System32 or the home folder.
    let system = env::var_os("SystemRoot").is_some_and(|w| cwd.starts_with(w));
    if cwd.parent().is_none() || system || env::home_dir().is_some_and(|h| h == cwd) {
        return bad(format!("{} is not a project folder; pass cwd", cwd.display()));
    }
    Ok((Ctx { project: path_id(&cwd), name: folder_name(&cwd), ..Default::default() }, None))
}

/// The folder that holds the project's files: nearest pin file or repo, else `cwd` itself.
pub fn root(cwd: &Path) -> PathBuf {
    let cwd = dunce::canonicalize(cwd).unwrap_or_else(|_| cwd.into());
    let top = cwd.ancestors().find(|d| d.join(".devreel.toml").is_file() || git_dirs(d).is_some());
    top.map(PathBuf::from).unwrap_or(cwd)
}

fn folder_name(p: &Path) -> String {
    p.file_name().unwrap_or(p.as_os_str()).to_string_lossy().into_owned()
}

fn path_id(p: &Path) -> String {
    format!("p{}", &blake3::hash(p.to_string_lossy().as_bytes()).to_hex()[..11])
}

/// The id becomes a folder name, so only safe characters pass.
fn read_pin(file: &Path) -> Result<Option<String>> {
    let Ok(text) = fs::read_to_string(file) else { return Ok(None) };
    let id = text.lines().find_map(|l| {
        let (k, v) = l.split_once('=')?;
        (k.trim() == "id").then(|| v.trim().trim_matches('"').to_string())
    });
    match id {
        Some(id)
            if !id.is_empty()
                && id.len() <= 64
                && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') =>
        {
            Ok(Some(id))
        }
        _ => bad(format!("{}: need a line like id = \"my-game\" (a-z, 0-9, -)", file.display())),
    }
}

/// (git dir, common dir) if `dir` is the top of a repo, worktree or submodule.
fn git_dirs(dir: &Path) -> Option<(PathBuf, PathBuf)> {
    let dot = dir.join(".git");
    let git = if dot.is_dir() {
        dot
    } else {
        let text = fs::read_to_string(&dot).ok()?;
        dir.join(text.strip_prefix("gitdir:")?.trim())
    };
    if !git.join("HEAD").is_file() {
        return None;
    }
    let common = match fs::read_to_string(git.join("commondir")) {
        Ok(c) => git.join(c.trim()),
        Err(_) => git.clone(),
    };
    Some((git, dunce::canonicalize(common).ok()?))
}

pub fn git_dirs_above(dir: &Path) -> Option<(PathBuf, PathBuf)> {
    dir.ancestors().find_map(git_dirs)
}

/// Reads HEAD from disk: spawning git costs tens of milliseconds on Windows.
fn head(git: &Path, common: &Path, dir: &Path) -> (Option<String>, Option<String>) {
    let Ok(head) = fs::read_to_string(git.join("HEAD")) else { return (None, None) };
    let head = head.trim();
    let Some(name) = head.strip_prefix("ref:").map(str::trim) else {
        return (None, short(head)); // detached
    };
    if name == "refs/heads/.invalid" {
        // reftable repo: refs are not plain files
        return (
            git_out(dir, &["symbolic-ref", "--short", "-q", "HEAD"]),
            git_out(dir, &["rev-parse", "-q", "--verify", "HEAD"]).and_then(|s| short(&s)),
        );
    }
    let commit = fs::read_to_string(common.join(name)).ok().and_then(|s| short(s.trim())).or_else(|| {
        let packed = fs::read_to_string(common.join("packed-refs")).ok()?;
        packed.lines().find_map(|l| {
            let (sha, r) = l.split_once(' ')?;
            if r == name { short(sha) } else { None }
        })
    });
    (Some(name.strip_prefix("refs/heads/").unwrap_or(name).to_string()), commit)
}

pub fn short(sha: &str) -> Option<String> {
    (sha.len() >= 40 && sha.bytes().all(|b| b.is_ascii_hexdigit())).then(|| sha[..12].to_string())
}

fn root_commit(dir: &Path) -> Option<String> {
    let out = git_out(dir, &["rev-list", "--max-parents=0", "HEAD"])?;
    short(out.lines().last()?.trim())
}

pub fn git_out(dir: &Path, args: &[&str]) -> Option<String> {
    let mut c = Command::new("git");
    c.arg("-C").arg(dir).args(args);
    // A daemon started from inside a git hook inherits these; they would point at the wrong repo.
    for v in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_COMMON_DIR", "GIT_PREFIX"] {
        c.env_remove(v);
    }
    quiet(&mut c, false);
    let out = c.output().ok()?;
    let s = String::from_utf8(out.stdout).ok()?.trim().to_string();
    (out.status.success() && !s.is_empty()).then_some(s)
}

/// No console window, and optionally below normal priority.
pub fn quiet(c: &mut Command, low: bool) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000 | if low { 0x4000 } else { 0 });
    }
    #[cfg(not(windows))]
    let _ = (c, low);
}

pub struct Who {
    pub agent: String,
    pub model: Option<String>,
    pub session: Option<String>,
}

pub fn who() -> Who {
    who_for(None)
}

/// `client` = name an MCP client gives for itself; more reliable than inherited env.
pub fn who_for(client: Option<&str>) -> Who {
    let get = |k: &str| env::var(k).ok().filter(|v| !v.trim().is_empty());
    let has = |p: &str| env::vars_os().any(|(k, _)| k.to_string_lossy().starts_with(p));
    let agent = get("DEVREEL_AGENT").unwrap_or_else(|| {
        if let Some(c) = client {
            let c = c.to_lowercase();
            let known = ["claude", "codex", "gemini", "cursor"].into_iter().find(|k| c.contains(k));
            return known.map_or(c, String::from);
        }
        // Codex before Claude: a Codex started from Claude Code inherits CLAUDECODE.
        let name = if ["CODEX_THREAD_ID", "CODEX_CI"].iter().any(|k| get(k).is_some()) || has("CODEX_SANDBOX") {
            "codex"
        } else if get("GEMINI_CLI").is_some() {
            "gemini"
        } else if get("CURSOR_AGENT").is_some() {
            "cursor"
        } else if get("CLAUDECODE").is_some() {
            "claude"
        } else if std::io::stdout().is_terminal() {
            "user"
        } else {
            "unknown"
        };
        name.into()
    });
    let session = get("DEVREEL_SESSION").or_else(|| match agent.as_str() {
        "codex" => get("CODEX_THREAD_ID"),
        "claude" => get("CLAUDE_CODE_SESSION_ID"),
        _ => None,
    });
    Who { agent, model: get("DEVREEL_MODEL"), session }
}

pub fn home() -> Result<PathBuf> {
    if let Some(h) = env::var_os("DEVREEL_HOME").filter(|h| !h.is_empty()) {
        return Ok(std::path::absolute(h)?);
    }
    env::home_dir()
        .map(|h| h.join(".devreel"))
        .ok_or_else(|| Error::Internal("no home folder; set DEVREEL_HOME".into()))
}
