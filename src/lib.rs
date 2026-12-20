pub mod capture;
pub mod client;
pub mod ctx;
pub mod daemon;
pub mod derive;
pub mod hook;
pub mod mcp;
pub mod media;
pub mod store;
pub mod setup;
pub mod story;
pub mod view;
pub mod web;

use serde::{Deserialize, Serialize};
use std::{fmt, path::PathBuf, sync::LazyLock};

pub const KINDS: [&str; 7] = ["note", "milestone", "decision", "bug", "fix", "commit", "release"];

fn check_kind(kind: &str) -> Result<()> {
    if !KINDS.contains(&kind) {
        return bad(format!("kind '{kind}' unknown; use {}", KINDS.join("|")));
    }
    Ok(())
}
pub const MAX_TITLE: usize = 200;

/// `Bad` = caller can fix it. `Internal` = retry later (the CLI spools on this).
#[derive(Debug)]
pub enum Error {
    Bad(String),
    Internal(String),
}

pub type Result<T> = std::result::Result<T, Error>;

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Error::Bad(m) | Error::Internal(m) => f.write_str(m),
        }
    }
}

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        Error::Internal(format!("database: {e}"))
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Internal(format!("io: {e}"))
    }
}

pub fn bad<T>(m: impl Into<String>) -> Result<T> {
    Err(Error::Bad(m.into()))
}

/// Unknown fields are rejected so a weak model gets an error, not silent data loss.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AddReq {
    pub cwd: PathBuf,
    pub title: String,
    pub kind: Option<String>,
    pub body: String,
    pub tags: Vec<String>,
    pub subject: Option<String>,
    pub media: Vec<MediaReq>,
    pub links: Vec<String>,
    pub agent: Option<String>,
    pub model: Option<String>,
    pub session: Option<String>,
    /// Idempotency key: a retried request never creates a second entry.
    pub key: Option<String>,
    /// Key of an entry this one takes over (amended commit). Keeps the old id.
    pub replaces: Option<String>,
    /// Full ids of a commit's parents, for the branch view.
    pub parents: Vec<String>,
    /// Filled by the CLI when spooling, so a late ingest keeps the original context.
    pub ts: Option<i64>,
    pub ctx: Option<ctx::Ctx>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MediaReq {
    pub path: PathBuf,
    #[serde(default)]
    pub caption: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct FindReq {
    pub cwd: PathBuf,
    pub text: String,
    pub kind: Option<String>,
    pub tag: Option<String>,
    pub agent: Option<String>,
    pub branch: Option<String>,
    pub subject: Option<String>,
    /// image | video | audio
    pub media: Option<String>,
    /// 30m, 12h, 7d, 2w or YYYY-MM-DD
    pub since: Option<String>,
    pub limit: Option<usize>,
    pub hide_commits: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GetReq {
    pub cwd: PathBuf,
    pub id: String,
    /// Original files instead of small previews.
    pub full: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BriefReq {
    pub cwd: PathBuf,
}

fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn opt(s: &Option<String>) -> Option<String> {
    s.as_deref().map(one_line).filter(|s| !s.is_empty())
}

impl AddReq {
    /// Runs in both CLI and daemon: a spooled entry must not turn out invalid later.
    pub fn normalize(&mut self) -> Result<()> {
        self.title = scrub(&one_line(&self.title));
        if self.title.is_empty() {
            return bad("title is empty");
        }
        let len = self.title.chars().count();
        if len > MAX_TITLE {
            return bad(format!("title is {len} chars, max {MAX_TITLE}; put detail in body"));
        }
        let kind = opt(&self.kind).unwrap_or_else(|| "note".into());
        check_kind(&kind)?;
        self.kind = Some(kind);
        self.body = scrub(self.body.trim());
        let mut tags: Vec<String> = self
            .tags
            .iter()
            .flat_map(|t| t.split(','))
            .map(clean_tag)
            .filter(|t| !t.is_empty())
            .collect();
        tags.sort();
        tags.dedup();
        self.tags = tags;
        self.subject = opt(&self.subject);
        if self.parents.iter().any(|p| ctx::short(p).is_none()) {
            return bad("parents must be full commit ids");
        }
        // Single word: the find output is space-separated.
        self.agent = Some(opt(&self.agent).unwrap_or_else(|| "unknown".into()).replace(' ', "-"));
        self.links = self.links.iter().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
        self.model = opt(&self.model);
        self.session = opt(&self.session);
        for m in &mut self.media {
            m.caption = scrub(&one_line(&m.caption));
        }
        Ok(())
    }
}

/// Agents paste logs, and logs contain keys. Only well-known shapes: prose must stay intact.
pub fn scrub(s: &str) -> String {
    static KEYS: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(concat!(
            r"(?s)-----BEGIN [A-Z ]*PRIVATE KEY-----.*?(?:-----END [A-Z ]*PRIVATE KEY-----|$)",
            r"|\b(?:sk-[A-Za-z0-9_-]{20,}|gh[pousr]_[A-Za-z0-9]{30,}|github_pat_\w{30,}|glpat-[\w-]{20,}",
            r"|AKIA[0-9A-Z]{16}|AIza[\w-]{35}|xox[abposr]-[A-Za-z0-9-]{10,}",
            r"|eyJ[\w-]{10,}\.[\w-]{10,}\.[\w-]{10,})",
        ))
        .unwrap()
    });
    static PAIRS: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r#"(?i)\b((?:[a-z0-9]+_)*(?:password|passwd|secret|token|api_?key)=)["']?[^\s"'&]{6,}["']?"#)
            .unwrap()
    });
    PAIRS.replace_all(&KEYS.replace_all(s, "[secret]"), "${1}[secret]").into_owned()
}

/// "UI / Inventory/" -> "ui/inventory"
pub fn clean_tag(t: &str) -> String {
    t.split('/')
        .map(|p| one_line(p).to_lowercase().replace(' ', "-"))
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join("/")
}

pub fn random_hex() -> String {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).expect("OS random source");
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}
