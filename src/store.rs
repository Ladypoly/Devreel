//! One SQLite file per project. Only the daemon opens it.

use crate::{AddReq, Error, FindReq, Result, bad, clean_tag, ctx::Ctx, derive, media, now_ms, random_hex};
use chrono::{DateTime, Datelike, Local, NaiveDate, TimeZone};
use rusqlite::{Connection, OptionalExtension, params, types::Value};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// Index = schema version before the step runs. Append only.
const MIGRATIONS: [&str; 3] = ["
CREATE TABLE meta(key TEXT PRIMARY KEY, value TEXT NOT NULL) STRICT, WITHOUT ROWID;
CREATE TABLE entry(
  seq INTEGER PRIMARY KEY,
  id TEXT NOT NULL UNIQUE,
  key TEXT NOT NULL UNIQUE,
  ts INTEGER NOT NULL,
  kind TEXT NOT NULL,
  title TEXT NOT NULL,
  body TEXT NOT NULL,
  agent TEXT NOT NULL,
  model TEXT,
  session TEXT,
  branch TEXT,
  commit_sha TEXT,
  subject TEXT
) STRICT;
CREATE INDEX entry_ts ON entry(ts);
CREATE INDEX entry_subject ON entry(subject, ts) WHERE subject IS NOT NULL;
CREATE TABLE tag(tag TEXT NOT NULL, seq INTEGER NOT NULL, PRIMARY KEY(tag, seq)) STRICT, WITHOUT ROWID;
CREATE INDEX tag_seq ON tag(seq);
CREATE TABLE asset(
  hash TEXT PRIMARY KEY,
  ext TEXT NOT NULL,
  mime TEXT NOT NULL,
  bytes INTEGER NOT NULL,
  w INTEGER, h INTEGER, duration_ms INTEGER,
  thumbhash BLOB,
  text TEXT
) STRICT, WITHOUT ROWID;
CREATE TABLE entry_asset(
  seq INTEGER NOT NULL, pos INTEGER NOT NULL, hash TEXT NOT NULL, caption TEXT NOT NULL,
  PRIMARY KEY(seq, pos)
) STRICT, WITHOUT ROWID;
CREATE INDEX entry_asset_hash ON entry_asset(hash);
CREATE TABLE link(seq INTEGER NOT NULL, target TEXT NOT NULL, PRIMARY KEY(seq, target)) STRICT, WITHOUT ROWID;
CREATE INDEX link_target ON link(target);
CREATE VIRTUAL TABLE fts USING fts5(
  title, body, tags, media,
  content='', contentless_delete=1, tokenize='porter unicode61', prefix='2 3'
);
", "
-- state: 0 = previews pending, 1 = done, 2 = failed
ALTER TABLE asset ADD COLUMN state INTEGER NOT NULL DEFAULT 0;
ALTER TABLE asset ADD COLUMN tries INTEGER NOT NULL DEFAULT 0;
ALTER TABLE asset ADD COLUMN error TEXT;
ALTER TABLE asset ADD COLUMN meta TEXT;
CREATE INDEX asset_pending ON asset(state) WHERE state = 0;
CREATE INDEX entry_kind ON entry(kind, ts);
", "
-- short ids of a commit's parents, separated by spaces
ALTER TABLE entry ADD COLUMN parents TEXT;
"];

/// For `entry e`: a bug stays open until a fix links it. CROSS keeps the planner from walking
/// every fix for every bug.
pub(crate) const OPEN_BUG: &str = "kind = 'bug' AND NOT EXISTS (SELECT 1 FROM link l CROSS JOIN entry f ON f.seq = l.seq
                   WHERE l.target = e.id AND f.kind = 'fix')";

/// A file that kills the daemon mid-job must not do it on every start.
const MAX_TRIES: i64 = 5;

pub struct Store {
    pub(crate) conn: Connection,
    pub(crate) media_dir: PathBuf,
    dir: PathBuf,
}

impl Store {
    pub fn open(dir: &Path) -> Result<Store> {
        fs::create_dir_all(dir)?;
        let _ = fs::remove_dir_all(dir.join("tmp")); // leftovers of a killed daemon
        let mut conn = Connection::open(dir.join("devreel.db"))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        let v: usize = conn.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? as usize;
        if v > MIGRATIONS.len() {
            return Err(Error::Internal("timeline was written by a newer devreel; update devreel".into()));
        }
        for (i, sql) in MIGRATIONS.iter().enumerate().skip(v) {
            let tx = conn.transaction()?;
            tx.execute_batch(sql)?;
            tx.pragma_update(None, "user_version", i as i64 + 1)?;
            tx.commit()?;
        }
        Ok(Store { conn, media_dir: dir.join("media"), dir: dir.into() })
    }

    /// `r` must be normalized. Returns the entry id.
    pub fn add(&mut self, r: &AddReq, ctx: &Ctx) -> Result<String> {
        let key = r.key.clone().unwrap_or_else(random_hex);
        let known = |c: &Connection, col: &str, v: &str| {
            c.query_row(&format!("SELECT id FROM entry WHERE {col} = ?"), [v], |r| r.get::<_, String>(0)).optional()
        };
        if let Some(id) = known(&self.conn, "key", &key)? {
            return Ok(id);
        }
        for l in &r.links {
            let url = l.starts_with("https://") || l.starts_with("http://");
            if !url && known(&self.conn, "id", l)?.is_none() {
                return bad(format!("link '{l}' is neither a URL nor an entry id"));
            }
        }
        let assets =
            r.media.iter().map(|m| media::ingest(&self.media_dir, &self.dir.join("tmp"), &m.path)).collect::<Result<Vec<_>>>()?;

        let tx = self.conn.transaction()?;
        tx.prepare_cached("INSERT INTO meta VALUES('name', ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value WHERE value <> excluded.value")?
            .execute([&ctx.name])?;
        let replaced = match &r.replaces {
            Some(k) => known(&tx, "key", k)?,
            None => None,
        };
        if let Some(id) = &replaced {
            delete_entry(&tx, id)?;
        }
        let mut attempt = 0;
        let id = loop {
            let id = replaced.clone().unwrap_or_else(|| make_id(&key, attempt));
            if known(&tx, "id", &id)?.is_none() {
                break id;
            }
            attempt += 1;
        };
        tx.prepare_cached(
            "INSERT INTO entry(id,key,ts,kind,title,body,agent,model,session,branch,commit_sha,subject,parents)
             VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?)",
        )?
        .execute(params![
            id, key, r.ts.unwrap_or_else(now_ms), r.kind, r.title, r.body, r.agent, r.model, r.session,
            ctx.branch, ctx.commit, r.subject,
            (!r.parents.is_empty()).then(|| r.parents.iter().filter_map(|p| crate::ctx::short(p)).collect::<Vec<_>>().join(" "))
        ])?;
        let seq = tx.last_insert_rowid();
        for t in &r.tags {
            tx.prepare_cached("INSERT INTO tag VALUES(?,?)")?.execute(params![t, seq])?;
        }
        for (pos, (a, m)) in assets.iter().zip(&r.media).enumerate() {
            tx.prepare_cached("INSERT OR IGNORE INTO asset(hash,ext,mime,bytes,w,h) VALUES(?,?,?,?,?,?)")?
                .execute(params![a.hash, a.ext, a.mime, a.bytes as i64, a.w, a.h])?;
            tx.prepare_cached("INSERT INTO entry_asset VALUES(?,?,?,?)")?
                .execute(params![seq, pos as i64, a.hash, m.caption])?;
        }
        for l in &r.links {
            tx.prepare_cached("INSERT OR IGNORE INTO link VALUES(?,?)")?.execute(params![seq, l])?;
        }
        let captions = r.media.iter().map(|m| m.caption.as_str()).collect::<Vec<_>>().join(" ");
        tx.prepare_cached("INSERT INTO fts(rowid,title,body,tags,media) VALUES(?,?,?,?,?)")?
            .execute(params![seq, r.title, r.body, r.tags.join(" "), captions])?;
        tx.commit()?;
        Ok(id)
    }

    /// WHERE clause and its values; `None` = the text holds nothing searchable, so no matches.
    pub(crate) fn filter(&self, r: &FindReq) -> Result<Option<(String, Vec<Value>)>> {
        let mut w: Vec<&str> = vec![];
        let mut p: Vec<Value> = vec![];
        if !r.text.trim().is_empty() {
            match fts_query(&r.text) {
                Some(q) => {
                    w.push("e.seq IN (SELECT rowid FROM fts WHERE fts MATCH ?)");
                    p.push(q.into());
                }
                None => return Ok(None),
            }
        }
        if let Some(t) = r.tag.as_deref().map(clean_tag).filter(|t| !t.is_empty()) {
            // 'ui' also matches 'ui/inventory'; '0' is the character after '/'.
            w.push("e.seq IN (SELECT seq FROM tag WHERE tag = ? OR (tag > ? AND tag < ?))");
            p.extend([t.clone().into(), format!("{t}/").into(), format!("{t}0").into()]);
        }
        if let Some(k) = &r.kind {
            crate::check_kind(k)?;
        }
        for (col, v) in [
            ("e.kind = ?", &r.kind),
            ("e.agent = ?", &r.agent),
            ("e.branch = ?", &r.branch),
            ("e.subject = ?", &r.subject),
        ] {
            if let Some(v) = v {
                w.push(col);
                p.push(v.clone().into());
            }
        }
        if let Some(m) = &r.media {
            if !["image", "video", "audio"].contains(&m.as_str()) {
                return bad("media must be image, video or audio");
            }
            w.push("EXISTS (SELECT 1 FROM entry_asset x JOIN asset a USING(hash) WHERE x.seq = e.seq AND a.mime LIKE ?)");
            p.push(format!("{m}/%").into());
        }
        if let Some(s) = &r.since {
            w.push("e.ts >= ?");
            p.push(parse_since(s)?.into());
        }
        if r.hide_commits {
            w.push("e.kind <> 'commit'");
        }
        let filter = if w.is_empty() { String::new() } else { format!("WHERE {}", w.join(" AND ")) };
        Ok(Some((filter, p)))
    }

    /// One line per entry, newest first: id, date, agent, kind, tags, title, media count.
    pub fn find(&self, r: &FindReq) -> Result<String> {
        let limit = r.limit.unwrap_or(10).clamp(1, 500);
        let Some((filter, mut p)) = self.filter(r)? else { return Ok("none".into()) };
        p.push((limit as i64 + 1).into());
        // Left alone, SQLite fetches and sorts every match: 27 ms for a common word in 100k
        // entries. Walking newest first and stopping at the limit takes 5 ms at worst.
        let walk = if filter.contains(" IN (SELECT") { "INDEXED BY entry_ts" } else { "" };
        let sql = format!(
            "SELECT e.id, e.ts, e.agent, e.kind, e.title,
               (SELECT group_concat(tag) FROM tag WHERE seq = e.seq),
               (SELECT count(*) FROM entry_asset WHERE seq = e.seq)
             FROM entry e {walk} {filter} ORDER BY e.ts DESC, e.seq DESC LIMIT ?"
        );
        let mut st = self.conn.prepare_cached(&sql)?;
        let mut lines = st
            .query_map(rusqlite::params_from_iter(p), |r| {
                let mut s = format!(
                    "{} {} {} {}",
                    r.get::<_, String>(0)?,
                    day(r.get(1)?),
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?
                );
                if let Some(t) = r.get::<_, Option<String>>(5)? {
                    s += &format!(" {t}");
                }
                s += &format!(" \"{}\"", r.get::<_, String>(4)?);
                let media: i64 = r.get(6)?;
                if media > 0 {
                    s += &format!(" +{media}");
                }
                Ok(s)
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if lines.is_empty() {
            return Ok("none".into());
        }
        if lines.len() > limit {
            lines.truncate(limit);
            lines.push("(more)".into());
        }
        Ok(lines.join("\n"))
    }

    /// Deletes an entry and every media file no other entry uses.
    pub fn remove(&mut self, id: &str) -> Result<String> {
        let tx = self.conn.transaction()?;
        if !delete_entry(&tx, id)? {
            return bad(format!("no entry '{id}' in this project"));
        }
        let gone: Vec<(String, String)> = tx
            .prepare("DELETE FROM asset WHERE hash NOT IN (SELECT hash FROM entry_asset) RETURNING hash, ext")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        tx.commit()?;
        for (hash, ext) in &gone {
            let _ = fs::remove_file(media::file_path(&self.media_dir, hash, ext));
            for s in ["256.webp", "512.webp", "1600.webp", "hover.mp4", "sprite.webp", "peaks.json"] {
                let _ = fs::remove_file(derive::thumb_path(&self.dir.join("thumbs"), hash, s));
            }
        }
        Ok(format!("removed {id}, {} media files", gone.len()))
    }

    pub fn pending(&self) -> Result<Vec<derive::Job>> {
        Ok(self
            .conn
            .prepare_cached("SELECT hash, ext, mime FROM asset WHERE state = 0")?
            .query_map([], |r| {
                let hash: String = r.get(0)?;
                Ok(derive::Job {
                    src: media::file_path(&self.media_dir, &hash, &r.get::<_, String>(1)?),
                    thumbs: self.dir.join("thumbs"),
                    tmp: self.dir.join("tmp"),
                    mime: r.get(2)?,
                    hash,
                })
            })?
            .collect::<rusqlite::Result<_>>()?)
    }

    /// False = give up on this file.
    pub fn start_job(&self, hash: &str) -> Result<bool> {
        let n = self.conn.execute(
            "UPDATE asset SET tries = tries + 1 WHERE hash = ? AND state = 0 AND tries < ?",
            params![hash, MAX_TRIES],
        )?;
        if n == 0 {
            self.conn.execute(
                "UPDATE asset SET state = 2, error = 'gave up after several tries' WHERE hash = ? AND state = 0",
                [hash],
            )?;
        }
        Ok(n == 1)
    }

    pub fn finish_job(&self, hash: &str, done: &std::result::Result<derive::Derived, derive::Fail>) -> Result<()> {
        match done {
            Ok(d) => self.conn.execute(
                "UPDATE asset SET state = 1, mime = coalesce(?, mime), w = coalesce(?, w), h = coalesce(?, h),
                   duration_ms = ?, thumbhash = ?, meta = ? WHERE hash = ?",
                params![d.mime, d.w, d.h, d.duration_ms, d.thumbhash, d.meta, hash],
            )?,
            Err(derive::Fail::NoFfmpeg) => {
                self.conn.execute("UPDATE asset SET tries = 0 WHERE hash = ?", [hash])?
            }
            Err(derive::Fail::Broken(e)) => {
                self.conn.execute("UPDATE asset SET state = 2, error = ? WHERE hash = ?", params![e, hash])?
            }
        };
        Ok(())
    }

    /// Start-of-session recap, about 300 tokens at most.
    pub fn brief(&self) -> Result<String> {
        let (n, last): (i64, Option<i64>) =
            self.conn.query_row("SELECT count(*), max(ts) FROM entry", [], |r| Ok((r.get(0)?, r.get(1)?)))?;
        let name: Option<String> =
            self.conn.query_row("SELECT value FROM meta WHERE key = 'name'", [], |r| r.get(0)).optional()?;
        let (Some(name), Some(last)) = (name, last) else { return Ok("empty timeline".into()) };
        let mut out = vec![format!("{name}: {n} entries, last {}", day(last))];
        for (head, filter, limit) in [
            (
                "open bugs (close: kind fix, link bug id)",
                OPEN_BUG,
                4,
            ),
            ("milestones", "kind IN ('milestone', 'release')", 3),
            ("decisions", "kind = 'decision'", 2),
            ("other", "kind IN ('note', 'fix')", 2),
        ] {
            let sql = format!("SELECT id, ts, title, count(*) OVER () FROM entry e WHERE {filter} ORDER BY ts DESC LIMIT {limit}");
            let mut total = 0i64;
            let rows = self
                .conn
                .prepare_cached(&sql)?
                .query_map([], |r| {
                    total = r.get(3)?;
                    let title: String = r.get(2)?;
                    let cut: String = title.chars().take(60).collect();
                    let dots = if cut.len() < title.len() { "…" } else { "" };
                    Ok(format!("{} {} {cut}{dots}", r.get::<_, String>(0)?, day(r.get(1)?)))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            if !rows.is_empty() {
                let more = if total > limit { format!(", {limit} of {total}") } else { String::new() };
                out.push(format!("{head}{more}:"));
                out.extend(rows);
            }
        }
        let branches = self
            .conn
            .prepare_cached(
                "SELECT branch, max(ts) FROM entry WHERE branch IS NOT NULL AND ts > ? GROUP BY branch ORDER BY 2 DESC LIMIT 5",
            )?
            .query_map([last - 14 * 86_400_000], |r| Ok(format!("{} {}", r.get::<_, String>(0)?, day(r.get(1)?))))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if !branches.is_empty() {
            out.push(format!("branches: {}", branches.join(", ")));
        }
        Ok(out.join("\n"))
    }

    pub fn get(&self, id: &str, full: bool) -> Result<String> {
        struct Row {
            seq: i64,
            head: String,
            title: String,
            body: String,
            extra: [(&'static str, Option<String>); 5],
        }
        let row = self
            .conn
            .query_row(
                "SELECT seq, ts, agent, kind, title, body, branch, commit_sha, subject, model, session
                 FROM entry WHERE id = ?",
                [id],
                |r| {
                    let t = local(r.get(1)?).format("%Y-%m-%d %H:%M");
                    Ok(Row {
                        seq: r.get(0)?,
                        head: format!("{id} {t} {} {}", r.get::<_, String>(2)?, r.get::<_, String>(3)?),
                        title: r.get(4)?,
                        body: r.get(5)?,
                        extra: [
                            ("branch", r.get(6)?),
                            ("commit", r.get(7)?),
                            ("subject", r.get(8)?),
                            ("model", r.get(9)?),
                            ("session", if full { r.get(10)? } else { None }),
                        ],
                    })
                },
            )
            .optional()?;
        let Some(row) = row else { return bad(format!("no entry '{id}' in this project")) };
        let list = |sql: &str| -> Result<Vec<String>> {
            Ok(self.conn.prepare_cached(sql)?.query_map([row.seq], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?)
        };
        let mut out = vec![row.head, row.title];
        if !row.body.is_empty() {
            out.push(row.body);
        }
        let tags = list("SELECT tag FROM tag WHERE seq = ? ORDER BY tag")?;
        if !tags.is_empty() {
            out.push(format!("tags: {}", tags.join(",")));
        }
        out.extend(row.extra.into_iter().filter_map(|(k, v)| Some(format!("{k}: {}", v?))));
        out.extend(list("SELECT target FROM link WHERE seq = ?")?.into_iter().map(|l| format!("link: {l}")));
        let mut st = self.conn.prepare_cached(
            "SELECT hash, ext, w, h, caption, mime, duration_ms, error FROM entry_asset JOIN asset USING(hash) WHERE seq = ? ORDER BY pos",
        )?;
        let mut rows = st.query([row.seq])?;
        while let Some(r) = rows.next()? {
            let hash: String = r.get(0)?;
            let mime: String = r.get(5)?;
            let mut s = mime.split('/').next().unwrap_or("media").to_string();
            let (w, h): (Option<i64>, Option<i64>) = (r.get(2)?, r.get(3)?);
            if let (Some(w), Some(h)) = (w, h) {
                s += &format!(" {w}x{h}");
            }
            if let Some(ms) = r.get::<_, Option<i64>>(6)? {
                s += &format!(" {:.1}s", ms as f64 / 1000.0);
            }
            if let Some(e) = r.get::<_, Option<String>>(7)? {
                s += &format!(" (no preview: {e})");
            }
            // A vision model pays by pixels, so it gets the 512 px version unless it asks.
            let small = derive::thumb_path(&self.dir.join("thumbs"), &hash, "512.webp");
            let path = if !full && w.max(h) > Some(512) && small.is_file() {
                small
            } else {
                media::file_path(&self.media_dir, &hash, &r.get::<_, String>(1)?)
            };
            s += &format!(": {}", path.display());
            let caption: String = r.get(4)?;
            if !caption.is_empty() {
                s += &format!(" \"{caption}\"");
            }
            out.push(s);
        }
        Ok(out.join("\n"))
    }
}

fn delete_entry(c: &Connection, id: &str) -> Result<bool> {
    let seq: Option<i64> = c.query_row("SELECT seq FROM entry WHERE id = ?", [id], |r| r.get(0)).optional()?;
    let Some(seq) = seq else { return Ok(false) };
    for sql in [
        "DELETE FROM fts WHERE rowid = ?",
        "DELETE FROM tag WHERE seq = ?",
        "DELETE FROM link WHERE seq = ?",
        "DELETE FROM entry_asset WHERE seq = ?",
        "DELETE FROM entry WHERE seq = ?",
    ] {
        c.execute(sql, [seq])?;
    }
    Ok(true)
}

/// Short, no look-alike letters. Grows when short ids run out.
fn make_id(key: &str, attempt: usize) -> String {
    const ABC: &[u8; 32] = b"0123456789abcdefghjkmnpqrstvwxyz";
    let h = blake3::hash(format!("{key}:{attempt}").as_bytes());
    h.as_bytes().iter().take(4 + attempt / 3).map(|b| ABC[(b % 32) as usize] as char).collect()
}

/// Every word must match, as a prefix. Quoting keeps FTS operators in user text harmless.
fn fts_query(text: &str) -> Option<String> {
    let q: Vec<String> = text
        .split_whitespace()
        .map(|t| t.replace('"', " "))
        .filter(|t| t.chars().any(char::is_alphanumeric))
        .map(|t| format!("\"{}\"*", t.trim()))
        .collect();
    (!q.is_empty()).then(|| q.join(" AND "))
}

fn local(ts: i64) -> DateTime<Local> {
    Local.timestamp_millis_opt(ts).single().unwrap_or_default()
}

fn day(ts: i64) -> String {
    let t = local(ts);
    let fmt = if t.year() == Local::now().year() { "%m-%d" } else { "%Y-%m-%d" };
    t.format(fmt).to_string()
}

fn parse_since(s: &str) -> Result<i64> {
    let s = s.trim();
    if let Ok(d) = NaiveDate::parse_from_str(s, "%Y-%m-%d") {
        let midnight = d.and_hms_opt(0, 0, 0).unwrap();
        if let Some(t) = Local.from_local_datetime(&midnight).earliest() {
            return Ok(t.timestamp_millis());
        }
    }
    let unit = match s.chars().last() {
        Some('m') => 60_000,
        Some('h') => 3_600_000,
        Some('d') => 86_400_000,
        Some('w') => 604_800_000,
        _ => 0,
    };
    match s.get(..s.len().saturating_sub(1)).and_then(|n| n.parse::<u32>().ok()) {
        Some(n) if unit > 0 => Ok(now_ms() - n as i64 * unit),
        _ => bad(format!("since '{s}' not understood; use 30m, 12h, 7d, 2w or YYYY-MM-DD")),
    }
}
