//! Read side for the UI. The index carries just enough to lay out every entry without loading
//! it; details follow only for what is on screen.

use crate::{
    FindReq, Result, bad, media,
    store::{OPEN_BUG, Store},
};
use chrono::{Days, Local, NaiveTime, TimeZone};
use rusqlite::{OptionalExtension, Row};
use serde_json::{Value as Json, json};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
};

/// More than one screen at the smallest zoom; keeps a bad request from loading everything.
const MAX_ITEMS: usize = 500;

pub(crate) fn b64(b: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    b.chunks(3)
        .flat_map(|c| {
            let n = (c[0] as u32) << 16
                | (*c.get(1).unwrap_or(&0) as u32) << 8
                | *c.get(2).unwrap_or(&0) as u32;
            (0..4).map(move |i| if i > c.len() { '=' } else { ABC[(n >> (18 - 6 * i) & 63) as usize] as char })
        })
        .collect()
}

/// Columns: hash, mime, w, h, duration_ms, thumbhash, state, meta
fn asset(r: &Row, at: usize) -> rusqlite::Result<Json> {
    let Some(hash) = r.get::<_, Option<String>>(at)? else { return Ok(Json::Null) };
    let meta: Option<String> = r.get(at + 7)?;
    Ok(json!({
        "hash": hash,
        "mime": r.get::<_, String>(at + 1)?,
        "w": r.get::<_, Option<i64>>(at + 2)?,
        "h": r.get::<_, Option<i64>>(at + 3)?,
        "ms": r.get::<_, Option<i64>>(at + 4)?,
        "blur": r.get::<_, Option<Vec<u8>>>(at + 5)?.map(|b| b64(&b)),
        "state": r.get::<_, i64>(at + 6)?,
        "meta": meta.and_then(|m| serde_json::from_str::<Json>(&m).ok()),
    }))
}

/// What the branch view puts side by side.
#[derive(Clone, Copy, PartialEq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum By {
    Branch,
    Agent,
}

/// Lane of every entry, and how lanes connect. Positions count from the newest entry.
#[derive(Default)]
struct Lanes {
    names: Vec<String>,
    ids: HashMap<String, usize>,
    of: Vec<usize>,
    at: Vec<Vec<usize>>,
    /// Commit at the oldest entry of each lane.
    first_sha: Vec<Option<String>>,
    /// Short commit id -> its entry. Notes carry the id of the commit they were written on.
    shas: HashMap<String, (usize, bool)>,
    /// Commits with their parents, and the title if it names a merged branch.
    commits: Vec<(usize, String, Option<String>)>,
}

impl Lanes {
    fn push(&mut self, name: String, kind: &str, sha: Option<String>, parents: Option<String>, title: &str) {
        let i = self.of.len();
        let lane = *self.ids.entry(name).or_insert_with_key(|n| {
            self.names.push(n.clone());
            self.at.push(vec![]);
            self.first_sha.push(None);
            self.names.len() - 1
        });
        self.of.push(lane);
        self.at[lane].push(i);
        let commit = kind == "commit";
        self.first_sha[lane].clone_from(&sha);
        if let Some(sha) = sha {
            let e = self.shas.entry(sha).or_insert((i, commit));
            if commit && !e.1 {
                *e = (i, true);
            }
        }
        let merged = commit.then(|| merged_branch(title)).flatten();
        if commit && (parents.is_some() || merged.is_some()) {
            self.commits.push((i, parents.unwrap_or_default(), merged));
        }
    }

    /// First entry of `lane` that is older than entry `i`.
    fn older(&self, lane: usize, i: usize) -> Option<usize> {
        self.at[lane].get(self.at[lane].partition_point(|j| *j <= i)).copied()
    }

    /// `i`'s counterpart in another lane, if that is older.
    fn other(&self, i: usize, sha: &str) -> Option<usize> {
        let (j, _) = *self.shas.get(sha)?;
        (j > i && self.of[j] != self.of[i]).then_some(j)
    }

    fn json(&self, by: By, colors: &HashMap<String, usize>) -> String {
        let trunk = (by == By::Branch && !self.names.is_empty()).then(|| {
            let named = ["main", "master", "trunk"].iter().find_map(|n| self.ids.get(*n).copied());
            named.unwrap_or_else(|| (0..self.at.len()).max_by_key(|l| self.at[*l].len()).unwrap())
        });
        let mut forks: Vec<Option<usize>> = vec![None; self.names.len()];
        let mut merges: Vec<(usize, usize)> = vec![];
        for (i, parents, title) in self.commits.iter().filter(|_| trunk.is_some()) {
            let lane = self.of[*i];
            let first = self.at[lane].last() == Some(i);
            let mut named = title.as_ref().and_then(|t| self.ids.get(t).copied()).filter(|l| *l != lane);
            for (k, p) in parents.split(' ').enumerate() {
                let Some(j) = self.other(*i, p) else { continue };
                if k == 0 && first {
                    forks[lane] = Some(j);
                } else {
                    merges.push((*i, j)); // k = 0: the branch was fast-forwarded
                    named = named.filter(|l| *l != self.of[j]);
                }
            }
            // A rebased branch has new commit ids, so only the name is left.
            if let Some(j) = named.and_then(|l| self.older(l, *i)) {
                merges.push((*i, j));
            }
        }
        // No logged first commit: where was HEAD at the first note? Failing that, the trunk.
        for (lane, fork) in forks.iter_mut().enumerate() {
            let i = *self.at[lane].last().unwrap();
            if fork.is_none() && trunk.is_some_and(|t| t != lane) {
                let head = self.first_sha[lane].as_ref().and_then(|s| self.other(i, s));
                *fork = head.or_else(|| self.older(trunk?, i));
            }
        }
        let lanes: Vec<Json> = self
            .names
            .iter()
            .zip(&forks)
            .map(|(n, f)| json!({"name": n, "c": colors.get(n).copied().unwrap_or(0), "fork": f}))
            .collect();
        format!(
            r#","l":{},"lanes":{},"merges":{},"trunk":{}"#,
            json!(self.of), json!(lanes), json!(merges), json!(trunk)
        )
    }
}

/// "Merge branch 'feat/ui' into main", "Merge pull request #12 from someone/feat/ui"
fn merged_branch(title: &str) -> Option<String> {
    let rest = title.strip_prefix("Merge ")?;
    if let Some((_, from)) = rest.strip_prefix("pull request ").and_then(|r| r.split_once(" from ")) {
        return from.split_once('/').map(|(_, b)| b.trim().to_string());
    }
    let name = rest.split('\'').nth(1)?;
    Some(name.strip_prefix("origin/").unwrap_or(name).to_string())
}

const ASSET: &str = "a.hash, a.mime, a.w, a.h, a.duration_ms, a.thumbhash, a.state, a.meta";

impl Store {
    /// Newest first. `s` = entry numbers, `r` = width/height x 100 (0 = unknown or no media),
    /// `t` = one letter per entry: i(mage) v(ideo) a(udio) n(one), `k` = kind, see `KIND`.
    /// With `by`, `Lanes` as well.
    pub fn index(&self, r: &FindReq, by: Option<By>) -> Result<String> {
        let mut seqs = String::new();
        let mut ratios = String::new();
        let (mut types, mut kinds) = (String::new(), String::new());
        let mut days: Vec<(String, u32)> = vec![];
        let mut lanes = Lanes::default();
        let more = match by {
            Some(By::Branch) => ", coalesce(e.branch, ''), e.commit_sha, e.parents, e.title",
            Some(By::Agent) => ", e.agent, NULL, NULL, ''",
            None => "",
        };
        if let Some((filter, p)) = self.filter(r)? {
            let sql = format!(
                "SELECT e.seq, e.ts, e.kind, a.mime, a.w, a.h{more} FROM entry e INDEXED BY entry_ts
                 LEFT JOIN entry_asset x ON x.seq = e.seq AND x.pos = 0 LEFT JOIN asset a ON a.hash = x.hash
                 {filter} ORDER BY e.ts DESC, e.seq DESC"
            );
            let mut st = self.conn.prepare_cached(&sql)?;
            let mut rows = st.query(rusqlite::params_from_iter(p))?;
            let mut day_start = i64::MAX;
            while let Some(r) = rows.next()? {
                let ts: i64 = r.get(1)?;
                // Calendar maths only when the day changes, not per entry.
                if ts < day_start || days.is_empty() {
                    let (name, start) = day_of(ts);
                    day_start = start;
                    days.push((name, 0));
                }
                days.last_mut().unwrap().1 += 1;
                if !seqs.is_empty() {
                    seqs.push(',');
                    ratios.push(',');
                }
                seqs += &r.get::<_, i64>(0)?.to_string();
                kinds.push(match r.get_ref(2)?.as_str().unwrap_or("") {
                    "milestone" => 'm',
                    "release" => 'r',
                    "decision" => 'd',
                    "bug" => 'b',
                    "fix" => 'f',
                    "commit" => 'c',
                    _ => 'n',
                });
                // Media is always image/, video/ or audio/.
                let mime: Option<String> = r.get(3)?;
                types.push(mime.and_then(|m| m.chars().next()).unwrap_or('n'));
                let (w, h): (Option<i64>, Option<i64>) = (r.get(4)?, r.get(5)?);
                let ratio = match (w, h) {
                    (Some(w), Some(h)) if w > 0 && h > 0 => (w * 100 / h).max(1),
                    _ => 0,
                };
                ratios += &ratio.to_string();
                if by.is_some() {
                    let kind = r.get_ref(2)?.as_str().unwrap_or("");
                    lanes.push(r.get(6)?, kind, r.get(7)?, r.get(8)?, r.get_ref(9)?.as_str().unwrap_or(""));
                }
            }
        }
        let days = serde_json::to_string(&days).unwrap();
        let lanes = match by {
            Some(by) => lanes.json(by, &self.branch_order()?),
            None => String::new(),
        };
        Ok(format!(r#"{{"days":{days},"s":[{seqs}],"r":[{ratios}],"t":"{types}","k":"{kinds}"{lanes}}}"#))
    }

    /// Branches by age. Gives each a colour that no filter changes.
    fn branch_order(&self) -> Result<HashMap<String, usize>> {
        let mut st = self.conn.prepare_cached("SELECT branch FROM entry WHERE branch IS NOT NULL GROUP BY 1 ORDER BY min(seq)")?;
        let names = st.query_map([], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(names.into_iter().enumerate().map(|(i, n)| (n, i)).collect())
    }

    /// Tags as a hierarchy: "ui/menu" also counts for "ui", once per entry. `""` = no tag.
    /// `s` = newest entries with a picture, `e` = newest entry, `spark` = entries over time.
    pub fn tree(&self, r: &FindReq) -> Result<Json> {
        const BARS: usize = 32;
        const SHOTS: usize = 10;
        #[derive(Default)]
        struct Node {
            n: u32,
            last: i64,
            newest: i64,
            bugs: u32,
            spark: [u32; BARS],
            shots: Vec<i64>,
        }
        let mut nodes: HashMap<String, Node> = HashMap::new();
        let (mut from, mut to) = (0, 0);
        if let Some((filter, p)) = self.filter(r)? {
            let p = rusqlite::params_from_iter(p);
            let range: (Option<i64>, Option<i64>) = self.conn.query_row(
                &format!("SELECT min(e.ts), max(e.ts) FROM entry e {filter}"),
                p.clone(),
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            (from, to) = (range.0.unwrap_or(0), range.1.unwrap_or(0));
            let bugs: HashSet<i64> = self
                .conn
                .prepare_cached(&format!("SELECT seq FROM entry e WHERE {OPEN_BUG}"))?
                .query_map([], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            let mut st = self.conn.prepare_cached(&format!(
                "SELECT e.seq, e.ts, (SELECT group_concat(tag) FROM tag WHERE seq = e.seq), a.thumbhash IS NOT NULL
                 FROM entry e INDEXED BY entry_ts
                 LEFT JOIN entry_asset x ON x.seq = e.seq AND x.pos = 0 LEFT JOIN asset a ON a.hash = x.hash
                 {filter} ORDER BY e.ts DESC, e.seq DESC"
            ))?;
            let mut rows = st.query(p)?;
            while let Some(r) = rows.next()? {
                let (seq, ts): (i64, i64) = (r.get(0)?, r.get(1)?);
                let bar = ((ts - from) * BARS as i64 / (to - from + 1)) as usize;
                let tags: Option<String> = r.get(2)?;
                let tags = tags.as_deref().unwrap_or("");
                let mut paths: Vec<&str> = vec![];
                for t in tags.split(',') {
                    for end in t.match_indices('/').map(|(i, _)| i).chain([t.len()]) {
                        if !paths.contains(&&t[..end]) {
                            paths.push(&t[..end]);
                        }
                    }
                }
                for path in paths {
                    if !nodes.contains_key(path) {
                        nodes.insert(path.into(), Node { last: ts, newest: seq, ..Default::default() });
                    }
                    let n = nodes.get_mut(path).unwrap();
                    n.n += 1;
                    n.spark[bar] += 1;
                    n.bugs += bugs.contains(&seq) as u32;
                    if n.shots.len() < SHOTS && r.get(3)? {
                        n.shots.push(seq);
                    }
                }
            }
        }
        let mut nodes: Vec<_> = nodes.into_iter().collect();
        nodes.sort_by(|a, b| a.0.cmp(&b.0));
        let nodes: Vec<Json> = nodes
            .iter()
            .map(|(t, n)| {
                json!({"t": t, "n": n.n, "last": n.last, "e": n.newest, "bugs": n.bugs, "spark": n.spark, "s": n.shots})
            })
            .collect();
        Ok(json!({"from": from, "to": to, "nodes": nodes}))
    }

    pub fn items(&self, seqs: &[i64]) -> Result<Json> {
        if seqs.len() > MAX_ITEMS {
            return bad(format!("at most {MAX_ITEMS} entries per request"));
        }
        let mut st = self.conn.prepare_cached(&format!(
            "SELECT e.seq, e.id, e.ts, e.kind, e.title, substr(e.body, 1, 280), e.agent, e.commit_sha,
               (SELECT group_concat(tag) FROM tag WHERE seq = e.seq),
               (SELECT count(*) FROM entry_asset WHERE seq = e.seq), {ASSET}
             FROM entry e LEFT JOIN entry_asset x ON x.seq = e.seq AND x.pos = 0
             LEFT JOIN asset a ON a.hash = x.hash WHERE e.seq = ?"
        ))?;
        let mut out = vec![];
        for s in seqs {
            let item = st.query_row([s], |r| {
                Ok(json!({
                    "seq": r.get::<_, i64>(0)?,
                    "id": r.get::<_, String>(1)?,
                    "ts": r.get::<_, i64>(2)?,
                    "kind": r.get::<_, String>(3)?,
                    "title": r.get::<_, String>(4)?,
                    "text": r.get::<_, String>(5)?,
                    "agent": r.get::<_, String>(6)?,
                    "commit": r.get::<_, Option<String>>(7)?,
                    "tags": split(r.get(8)?),
                    "n": r.get::<_, i64>(9)?,
                    "m": asset(r, 10)?,
                }))
            });
            out.extend(item.optional()?);
        }
        Ok(Json::Array(out))
    }

    /// Every picture of one subject, oldest first, as `items`.
    pub fn versions(&self, subject: &str) -> Result<Json> {
        let mut seqs = self
            .conn
            .prepare_cached(
                "SELECT e.seq FROM entry e JOIN entry_asset x ON x.seq = e.seq AND x.pos = 0 JOIN asset a USING(hash)
                 WHERE e.subject = ? AND (a.mime LIKE 'image/%' OR a.mime LIKE 'video/%') ORDER BY e.ts DESC, e.seq DESC LIMIT ?",
            )?
            .query_map(rusqlite::params![subject, MAX_ITEMS as i64], |r| r.get(0))?
            .collect::<rusqlite::Result<Vec<i64>>>()?;
        seqs.reverse();
        self.items(&seqs)
    }

    pub fn entry(&self, id: &str) -> Result<Json> {
        let found = self
            .conn
            .query_row(
                "SELECT seq, ts, kind, title, body, agent, model, session, branch, commit_sha, subject,
                   (SELECT group_concat(tag) FROM tag WHERE seq = entry.seq),
                   (SELECT count(*) FROM entry o WHERE o.subject = entry.subject)
                 FROM entry WHERE id = ?",
                [id],
                |r| {
                    let s = |i| r.get::<_, Option<String>>(i);
                    Ok((
                        r.get::<_, i64>(0)?,
                        json!({
                            "seq": r.get::<_, i64>(0)?, "id": id, "ts": r.get::<_, i64>(1)?, "kind": s(2)?,
                            "title": s(3)?, "body": s(4)?, "agent": s(5)?, "model": s(6)?, "session": s(7)?,
                            "branch": s(8)?, "commit": s(9)?, "subject": s(10)?, "tags": split(s(11)?),
                            "versions": r.get::<_, i64>(12)?,
                        }),
                    ))
                },
            )
            .optional()?;
        let Some((seq, mut e)) = found else { return bad(format!("no entry '{id}' in this project")) };
        e["media"] = self
            .conn
            .prepare_cached(&format!(
                "SELECT x.caption, a.error, {ASSET} FROM entry_asset x JOIN asset a USING(hash) WHERE x.seq = ? ORDER BY x.pos"
            ))?
            .query_map([seq], |r| {
                let mut a = asset(r, 2)?;
                a["caption"] = json!(r.get::<_, String>(0)?);
                a["error"] = json!(r.get::<_, Option<String>>(1)?);
                Ok(a)
            })?
            .collect::<rusqlite::Result<_>>()?;
        let link = |r: &Row| {
            Ok(json!({
                "target": r.get::<_, String>(0)?,
                "title": r.get::<_, Option<String>>(1)?,
                "kind": r.get::<_, Option<String>>(2)?,
            }))
        };
        e["links"] = self
            .conn
            .prepare_cached("SELECT l.target, o.title, o.kind FROM link l LEFT JOIN entry o ON o.id = l.target WHERE l.seq = ?")?
            .query_map([seq], link)?
            .collect::<rusqlite::Result<_>>()?;
        e["backlinks"] = self
            .conn
            .prepare_cached("SELECT o.id, o.title, o.kind FROM link l JOIN entry o ON o.seq = l.seq WHERE l.target = ?")?
            .query_map([id], link)?
            .collect::<rusqlite::Result<_>>()?;
        Ok(e)
    }

    /// Values for filter suggestions, most used first.
    pub fn facets(&self) -> Result<Json> {
        let list = |sql: &str| -> Result<Json> {
            Ok(self
                .conn
                .prepare_cached(sql)?
                .query_map([], |r| Ok(json!([r.get::<_, String>(0)?, r.get::<_, i64>(1)?])))?
                .collect::<rusqlite::Result<_>>()?)
        };
        Ok(json!({
            "agent": list("SELECT agent, count(*) FROM entry GROUP BY 1 ORDER BY 2 DESC LIMIT 50")?,
            "kind": list("SELECT kind, count(*) FROM entry GROUP BY 1 ORDER BY 2 DESC")?,
            "branch": list("SELECT branch, count(*) FROM entry WHERE branch IS NOT NULL GROUP BY 1 ORDER BY 2 DESC LIMIT 100")?,
            "tag": list("SELECT tag, count(*) FROM tag GROUP BY 1 ORDER BY 2 DESC LIMIT 300")?,
            "subject": list("SELECT subject, count(*) FROM entry WHERE subject IS NOT NULL GROUP BY 1 ORDER BY 2 DESC LIMIT 100")?,
        }))
    }

    /// One card in the project switcher; `None` while the project is empty.
    pub fn card(&self) -> Result<Option<Json>> {
        let (n, last): (i64, Option<i64>) =
            self.conn.query_row("SELECT count(*), max(ts) FROM entry", [], |r| Ok((r.get(0)?, r.get(1)?)))?;
        if n == 0 {
            return Ok(None);
        }
        let name: Option<String> =
            self.conn.query_row("SELECT value FROM meta WHERE key = 'name'", [], |r| r.get(0)).optional()?;
        let cover = self
            .conn
            .query_row(
                &format!(
                    "SELECT {ASSET} FROM entry e INDEXED BY entry_ts JOIN entry_asset x ON x.seq = e.seq
                     JOIN asset a USING(hash) WHERE a.thumbhash IS NOT NULL ORDER BY e.ts DESC LIMIT 1"
                ),
                [],
                |r| asset(r, 0),
            )
            .optional()?;
        Ok(Some(json!({"name": name, "entries": n, "last": last, "cover": cover})))
    }

    /// Original file and its type.
    pub fn original(&self, hash: &str) -> Result<Option<(PathBuf, String)>> {
        Ok(self
            .conn
            .query_row("SELECT ext, mime FROM asset WHERE hash = ?", [hash], |r| {
                Ok((media::file_path(&self.media_dir, hash, &r.get::<_, String>(0)?), r.get(1)?))
            })
            .optional()?)
    }
}

fn split(tags: Option<String>) -> Vec<String> {
    tags.map(|t| t.split(',').map(String::from).collect()).unwrap_or_default()
}

/// Local date, and the first millisecond of that date.
fn day_of(ts: i64) -> (String, i64) {
    let d = Local.timestamp_millis_opt(ts).single().unwrap_or_default().date_naive();
    // Some zones skip midnight when clocks change; then the day starts at 01:00.
    let start = [0, 1, 2].iter().find_map(|h| Local.from_local_datetime(&d.and_time(NaiveTime::from_hms_opt(*h, 0, 0)?)).earliest());
    let start = start.unwrap_or_else(|| Local.from_utc_datetime(&(d - Days::new(1)).and_time(NaiveTime::MIN)));
    (d.to_string(), start.timestamp_millis())
}
