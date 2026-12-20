//! A devlog page made from the timeline: chapters end at milestones, or follow the calendar.
//! One HTML file. Saved, it holds its pictures and works offline.

use crate::{FindReq, Result, bad, derive, media, random_hex, store::Store, view::b64, web};
use chrono::{DateTime, Datelike, Local, TimeZone};
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd, html};
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fmt::Write,
    fs,
    path::{Path, PathBuf},
};

/// Marks a saved page as ours, so the next one may replace it.
pub const MADE: &str = "Made with Devreel";
const MAX_CHAPTERS: usize = 60;
const SHOTS: usize = 6;
/// Bigger sounds stay out of a saved page.
const MAX_SOUND: u64 = 5_000_000;

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Chapters {
    /// milestones if there are some, else weeks, months or years
    #[default]
    Auto,
    Milestone,
    Release,
    Week,
    Month,
    Year,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct StoryReq {
    pub find: FindReq,
    pub by: Chapters,
    pub title: Option<String>,
}

#[derive(Clone)]
struct Media {
    hash: String,
    mime: String,
    w: i64,
    h: i64,
    caption: String,
    original: PathBuf,
}

impl Media {
    fn is(&self, kind: &str) -> bool {
        self.mime.starts_with(kind)
    }
}

#[derive(Clone)]
struct Item {
    seq: i64,
    ts: i64,
    kind: String,
    title: String,
    agent: String,
    subject: Option<String>,
    media: Option<Media>,
}

impl Item {
    fn visual(&self) -> bool {
        self.media.as_ref().is_some_and(|m| !m.is("audio/"))
    }
    fn image(&self) -> bool {
        self.media.as_ref().is_some_and(|m| m.is("image/"))
    }
    fn marks(&self) -> bool {
        self.kind == "milestone" || self.kind == "release"
    }
}

struct Chapter {
    title: String,
    kind: &'static str,
    body: String,
    from: i64,
    to: i64,
    hero: Option<Item>,
    /// Same subject, then and now.
    pair: Option<(Item, Item)>,
    shots: Vec<Item>,
    sounds: Vec<Item>,
    decisions: Vec<(Item, String)>,
    fixes: Vec<String>,
    entries: usize,
    commits: usize,
    agents: Vec<(String, usize)>,
}

pub struct Story {
    title: String,
    chapters: Vec<Chapter>,
    cover: Option<Item>,
    from: i64,
    to: i64,
    entries: usize,
    agents: Vec<(String, usize)>,
    by: Chapters,
}

fn local(ts: i64) -> DateTime<Local> {
    Local.timestamp_millis_opt(ts).single().unwrap_or_default()
}

/// "Dec 3", "Dec 3 – 9, 2026", "Nov 28 – Dec 2, 2026"
fn range(from: i64, to: i64) -> String {
    let (a, b) = (local(from), local(to));
    let end = b.format("%b %-d, %Y");
    if a.date_naive() == b.date_naive() {
        end.to_string()
    } else if a.year() != b.year() {
        format!("{} – {end}", a.format("%b %-d, %Y"))
    } else if a.month() != b.month() {
        format!("{} – {end}", a.format("%b %-d"))
    } else {
        format!("{} – {}", a.format("%b %-d"), b.format("%-d, %Y"))
    }
}

fn agents(items: &[Item]) -> Vec<(String, usize)> {
    let mut n: BTreeMap<&str, usize> = BTreeMap::new();
    for i in items {
        *n.entry(&i.agent).or_default() += 1;
    }
    let mut v: Vec<_> = n.into_iter().map(|(a, n)| (a.to_string(), n)).collect();
    v.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    v
}

/// End of each chapter in `items` (exclusive).
fn cut(items: &[Item], by: Chapters) -> Vec<usize> {
    let mut ends: Vec<usize> = match by {
        Chapters::Milestone => (1..=items.len()).filter(|i| items[i - 1].marks()).collect(),
        Chapters::Release => (1..=items.len()).filter(|i| items[i - 1].kind == "release").collect(),
        _ => {
            let key = |i: &Item| {
                let d = local(i.ts).date_naive();
                match by {
                    Chapters::Week => (d.iso_week().year(), d.iso_week().week()),
                    Chapters::Month => (d.year(), d.month()),
                    _ => (d.year(), 0),
                }
            };
            (1..items.len()).filter(|i| key(&items[i - 1]) != key(&items[*i])).collect()
        }
    };
    if !items.is_empty() && ends.last() != Some(&items.len()) {
        ends.push(items.len());
    }
    ends
}

/// `n` spread evenly, always with the last one.
fn spread<T: Clone>(v: &[T], n: usize) -> Vec<T> {
    if v.len() <= n {
        return v.to_vec();
    }
    (1..=n).map(|i| v[i * v.len() / n - 1].clone()).collect()
}

pub fn collect(s: &Store, r: &StoryReq) -> Result<Story> {
    let Some((filter, p)) = s.filter(&r.find)? else { return bad("no entries match") };
    let mut st = s.conn.prepare_cached(&format!(
        "SELECT e.seq, e.ts, e.kind, e.title, e.agent, e.subject, a.hash, a.mime, a.w, a.h, a.ext, x.caption
         FROM entry e INDEXED BY entry_ts LEFT JOIN entry_asset x ON x.seq = e.seq AND x.pos = 0
         LEFT JOIN asset a ON a.hash = x.hash AND (a.state = 1 OR a.mime = 'image/svg+xml')
         {filter} ORDER BY e.ts, e.seq"
    ))?;
    let items = st
        .query_map(rusqlite::params_from_iter(p), |r| {
            let hash: Option<String> = r.get(6)?;
            let media = match hash {
                Some(hash) => Some(Media {
                    original: media::file_path(&s.media_dir, &hash, &r.get::<_, String>(10)?),
                    mime: r.get(7)?,
                    w: r.get::<_, Option<i64>>(8)?.unwrap_or(16),
                    h: r.get::<_, Option<i64>>(9)?.unwrap_or(9),
                    caption: r.get(11)?,
                    hash,
                }),
                None => None,
            };
            Ok(Item {
                seq: r.get(0)?,
                ts: r.get(1)?,
                kind: r.get(2)?,
                title: r.get(3)?,
                agent: r.get(4)?,
                subject: r.get(5)?,
                media,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if items.is_empty() {
        return bad("no entries match");
    }

    let (by, ends) = if r.by == Chapters::Auto {
        let marks = |k: Chapters, n: usize| {
            let e = cut(&items, k);
            let found = items.iter().any(|i| if k == Chapters::Release { i.kind == "release" } else { i.marks() });
            (found && e.len() <= n).then_some((k, e))
        };
        marks(Chapters::Milestone, 24)
            .or_else(|| marks(Chapters::Release, 24))
            .or_else(|| {
                [(Chapters::Week, 12), (Chapters::Month, 24)]
                    .into_iter()
                    .map(|(k, n)| (k, cut(&items, k), n))
                    .find(|(_, e, n)| e.len() <= *n)
                    .map(|(k, e, _)| (k, e))
            })
            .unwrap_or_else(|| (Chapters::Year, cut(&items, Chapters::Year)))
    } else {
        (r.by, cut(&items, r.by))
    };
    if ends.len() > MAX_CHAPTERS {
        return bad(format!("{} chapters, at most {MAX_CHAPTERS}; narrow it down or use longer chapters", ends.len()));
    }

    let body = |i: &Item| -> Result<String> {
        Ok(s.conn.prepare_cached("SELECT body FROM entry WHERE seq = ?")?.query_row([i.seq], |r| r.get(0))?)
    };
    // First picture of each subject, for "then and now".
    let mut first: HashMap<&str, &Item> = HashMap::new();
    for i in items.iter().filter(|i| i.image()) {
        if let Some(s) = &i.subject {
            first.entry(s).or_insert(i);
        }
    }
    let mut chapters = vec![];
    let mut start = 0;
    for end in ends {
        let part = &items[start..end];
        start = end;
        let last = part.last().unwrap();
        let lead = match by {
            Chapters::Milestone => last.marks(),
            Chapters::Release => last.kind == "release",
            _ => false,
        };
        let hero = if lead && last.visual() { Some(last) } else { part.iter().rev().find(|i| i.visual()) };

        // The subject that came the longest way; the hero makes the best "now".
        let pair = part
            .iter()
            .rev()
            .filter(|i| i.image())
            .filter_map(|now| {
                let then = *first.get(now.subject.as_deref()?)?;
                let shape = |i: &Item| i.media.as_ref().map_or(1.0, |m| m.w as f64 / m.h as f64);
                (then.seq != now.seq && (shape(then) / shape(now) - 1.0).abs() < 0.05).then_some((then, now))
            })
            .max_by_key(|(then, now)| (hero.is_some_and(|h| h.seq == now.seq), now.ts - then.ts));
        // The next change of this subject is compared with what was shown here.
        if let Some((s, now)) = pair.and_then(|(_, now)| Some((now.subject.as_deref()?, now))) {
            first.insert(s, now);
        }
        let hero = hero.filter(|h| pair.is_none_or(|(_, now)| now.seq != h.seq));

        // Newest picture per subject, without those shown already.
        let mut seen: HashSet<&str> = pair.iter().filter_map(|(_, n)| n.subject.as_deref()).collect();
        seen.extend(hero.and_then(|h| h.subject.as_deref()));
        let mut hashes: HashSet<&str> = [hero, pair.map(|p| p.0), pair.map(|p| p.1)]
            .into_iter()
            .flatten()
            .filter_map(|i| i.media.as_ref().map(|m| m.hash.as_str()))
            .collect();
        let mut shots: Vec<Item> = part
            .iter()
            .rev()
            .filter(|i| i.visual() && i.subject.as_deref().is_none_or(|s| seen.insert(s)))
            .filter(|i| hashes.insert(&i.media.as_ref().unwrap().hash))
            .cloned()
            .collect();
        shots.reverse();

        let decisions: Vec<&Item> = part.iter().filter(|i| i.kind == "decision").collect();
        let sounds: Vec<Item> =
            part.iter().filter(|i| i.media.as_ref().is_some_and(|m| m.is("audio/"))).cloned().collect();
        let (from, to) = (part[0].ts, last.ts);
        chapters.push(Chapter {
            title: if lead {
                last.title.clone()
            } else {
                match by {
                    Chapters::Milestone | Chapters::Release => "Since then".into(),
                    Chapters::Month => local(from).format("%B %Y").to_string(),
                    Chapters::Year => local(from).format("%Y").to_string(),
                    _ => range(from, to),
                }
            },
            kind: match (lead, last.kind.as_str()) {
                (true, "release") => "Release",
                (true, _) => "Milestone",
                _ => "",
            },
            body: if lead { body(last)? } else { String::new() },
            from,
            to,
            hero: hero.cloned(),
            pair: pair.map(|(a, b)| (a.clone(), b.clone())),
            shots: spread(&shots, SHOTS),
            sounds: spread(&sounds, 2),
            decisions: spread(&decisions, 4).into_iter().map(|d| Ok((d.clone(), body(d)?))).collect::<Result<_>>()?,
            fixes: part.iter().filter(|i| i.kind == "fix").map(|i| i.title.clone()).collect(),
            entries: part.len(),
            commits: part.iter().filter(|i| i.kind == "commit").count(),
            agents: agents(part),
        });
    }
    let name: Option<String> =
        s.conn.query_row("SELECT value FROM meta WHERE key = 'name'", [], |r| r.get(0)).optional()?;
    let cover = items.iter().rev().find(|i| i.marks() && i.image()).or(items.iter().rev().find(|i| i.image()));
    Ok(Story {
        title: r.title.clone().filter(|t| !t.trim().is_empty()).or(name).unwrap_or_else(|| "Project".into()),
        cover: cover.cloned(),
        from: items[0].ts,
        to: items.last().unwrap().ts,
        entries: items.len(),
        agents: agents(&items),
        chapters,
        by,
    })
}

pub enum Target<'a> {
    /// Shown by the daemon: `project`, and the address's filters for the links on the page.
    Page { project: &'a str, query: &'a str },
    /// One file that holds everything; `thumbs` = folder of the previews.
    File { thumbs: &'a Path },
}

/// Text to HTML text. Quotes too, so it also fits into attributes.
fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;")
}

/// Markdown without raw HTML, pictures, or links to anything but web pages.
fn markdown(s: &str) -> String {
    let mut skip = vec![];
    let events = Parser::new_ext(s, Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH).filter_map(move |e| match e {
        Event::Html(t) | Event::InlineHtml(t) => Some(Event::Text(t)),
        Event::Start(Tag::Image { .. }) | Event::End(TagEnd::Image) => None,
        Event::Start(Tag::Link { ref dest_url, .. }) => {
            let ok = dest_url.starts_with("https://") || dest_url.starts_with("http://");
            skip.push(!ok);
            ok.then_some(e)
        }
        Event::End(TagEnd::Link) => (!skip.pop().unwrap_or(false)).then_some(e),
        e => Some(e),
    });
    let mut out = String::new();
    html::push_html(&mut out, events);
    out
}

/// First paragraph, plain.
fn gist(s: &str) -> String {
    let p = s.split("\n\n").map(str::trim).find(|p| !p.is_empty()).unwrap_or("");
    let p = p.replace(['*', '`', '#', '>'], "");
    let p = p.split_whitespace().collect::<Vec<_>>().join(" ");
    if p.chars().count() <= 220 { p } else { p.chars().take(219).chain(['…']).collect() }
}

fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

const COLORS: [(&str, &str); 6] = [
    ("claude", "oklch(0.7 0.13 45)"),
    ("codex", "oklch(0.74 0.1 175)"),
    ("gemini", "oklch(0.7 0.13 265)"),
    ("cursor", "oklch(0.78 0.02 250)"),
    ("qwen", "oklch(0.7 0.14 325)"),
    ("user", "oklch(0.82 0.09 95)"),
];

/// Same colours as on the timeline (format.ts).
fn color(agent: &str) -> String {
    if let Some((_, c)) = COLORS.iter().find(|(a, _)| *a == agent) {
        return c.to_string();
    }
    let h = agent.encode_utf16().fold(0u32, |h, c| (h * 31 + c as u32) % 360);
    format!("oklch(0.72 0.12 {h})")
}

struct Out<'a> {
    html: String,
    target: Target<'a>,
    /// Small previews in the picture rows, when there are many.
    small: bool,
}

impl Out<'_> {
    /// `None` = file is missing, or too big to go along.
    fn src(&self, m: &Media, want: &str) -> Option<String> {
        let long = m.w.max(m.h);
        let suffix = match want {
            "clip" => "hover.mp4",
            "sound" => "",
            _ if m.mime == "image/svg+xml" => "",
            _ if long <= 256 => "256.webp",
            "small" => "512.webp",
            _ if long <= 512 => "512.webp",
            _ => "1600.webp",
        };
        match &self.target {
            Target::Page { project, .. } if suffix.is_empty() => Some(format!("/media/{project}/{}", m.hash)),
            Target::Page { project, .. } => Some(format!("/thumb/{project}/{}-{suffix}", m.hash)),
            Target::File { thumbs } => {
                let (path, mime) = match suffix {
                    "" => (m.original.clone(), m.mime.as_str()),
                    "hover.mp4" => (derive::thumb_path(thumbs, &m.hash, suffix), "video/mp4"),
                    _ => (derive::thumb_path(thumbs, &m.hash, suffix), "image/webp"),
                };
                if suffix.is_empty() && fs::metadata(&path).ok()?.len() > MAX_SOUND {
                    return None;
                }
                Some(format!("data:{mime};base64,{}", b64(&fs::read(path).ok()?)))
            }
        }
    }

    fn picture(&mut self, i: &Item, want: &str) {
        let m = i.media.as_ref().unwrap();
        let alt = esc(if m.caption.is_empty() { &i.title } else { &m.caption });
        let size = format!(r#"width="{}" height="{}""#, m.w, m.h);
        let clip = if m.is("video/") { self.src(m, "clip") } else { None };
        let _ = match (clip, self.src(m, want)) {
            (Some(v), poster) => write!(
                self.html,
                r#"<video src="{v}" poster="{}" {size} autoplay muted loop playsinline aria-label="{alt}"></video>"#,
                poster.unwrap_or_default()
            ),
            (None, Some(s)) => {
                write!(self.html, r#"<img src="{s}" {size} alt="{alt}" loading="lazy" decoding="async">"#)
            }
            _ => write!(self.html, r#"<span class="gone">{alt}</span>"#),
        };
    }

    fn figure(&mut self, i: &Item, class: &str, want: &str, caption: bool) {
        let m = i.media.as_ref().unwrap();
        let ratio = (m.w as f64 / m.h.max(1) as f64).clamp(0.3, 4.0);
        let _ = write!(self.html, r#"<figure class="{class}" style="--r:{ratio:.3}">"#);
        self.picture(i, want);
        if caption {
            let _ = write!(self.html, "<figcaption>{}</figcaption>", esc(&i.title));
        }
        self.html.push_str("</figure>");
    }

    fn chapter(&mut self, c: &Chapter, n: usize) {
        let _ = write!(self.html, r#"<section class="chapter {}" id="c{n}"><div class="side">"#, c.kind.to_lowercase());
        if !c.kind.is_empty() {
            let _ = write!(self.html, r#"<p class="kind">{}</p>"#, c.kind);
        }
        let _ = write!(self.html, "<h2>{}</h2>", esc(&c.title));
        let dates = range(c.from, c.to);
        if dates != c.title {
            let _ = write!(self.html, r#"<p class="when">{dates}</p>"#);
        }
        if !c.body.trim().is_empty() {
            let _ = write!(self.html, r#"<div class="text">{}</div>"#, markdown(&c.body));
        }
        let mut facts = vec![count(c.entries, "entry", "entries")];
        if c.commits > 0 {
            facts.push(count(c.commits, "commit", "commits"));
        }
        let _ = write!(self.html, r#"<p class="facts">{}</p><p class="who">"#, facts.join(", "));
        for (a, _) in c.agents.iter().take(6) {
            let _ = write!(self.html, r#"<span><i style="background:{}"></i>{}</span>"#, color(a), esc(a));
        }
        self.html.push_str(r#"</p></div><div class="main">"#);

        if let Some(h) = &c.hero {
            self.figure(h, "hero", "big", h.title != c.title);
        }
        if let Some((a, b)) = &c.pair {
            let m = b.media.as_ref().unwrap();
            let _ = write!(
                self.html,
                r#"<figure class="pair" style="--r:{:.3}"><div class="two">"#,
                m.w as f64 / m.h.max(1) as f64
            );
            self.picture(a, "big");
            self.picture(b, "big");
            let what = b.subject.as_deref().unwrap_or("Before and after");
            let _ = write!(
                self.html,
                r#"<b class="then">{}</b><b class="now">{}</b><input type="range" min="0" max="100" step="0.1" value="50" aria-label="Compare {}"></div><figcaption>{}</figcaption></figure>"#,
                local(a.ts).format("%b %-d"),
                local(b.ts).format("%b %-d"),
                esc(what),
                if b.title == c.title { String::new() } else { esc(&b.title) }
            );
        }
        if !c.shots.is_empty() {
            self.html.push_str(r#"<div class="shots">"#);
            let want = if self.small { "small" } else { "big" };
            for s in &c.shots {
                self.figure(s, "shot", want, true);
            }
            self.html.push_str("</div>");
        }
        for s in &c.sounds {
            if let Some(src) = self.src(s.media.as_ref().unwrap(), "sound") {
                let _ = write!(
                    self.html,
                    r#"<figure class="sound"><figcaption>{}</figcaption><audio src="{src}" controls preload="none"></audio></figure>"#,
                    esc(&s.title)
                );
            }
        }
        if !c.decisions.is_empty() {
            self.html.push_str(r#"<div class="list decided"><h3>Decided</h3><dl>"#);
            for (d, body) in &c.decisions {
                let _ = write!(self.html, "<dt>{}</dt><dd>{}</dd>", esc(&d.title), esc(&gist(body)));
            }
            self.html.push_str("</dl></div>");
        }
        if !c.fixes.is_empty() {
            self.html.push_str(r#"<div class="list fixed"><h3>Fixed</h3><ul>"#);
            let show = if c.fixes.len() > 6 { 5 } else { c.fixes.len() };
            for f in &c.fixes[c.fixes.len() - show..] {
                let _ = write!(self.html, "<li>{}</li>", esc(f));
            }
            if c.fixes.len() > show {
                let _ = write!(self.html, r#"<li class="more">{} more</li>"#, c.fixes.len() - show);
            }
            self.html.push_str("</ul></div>");
        }
        self.html.push_str("</div></section>");
    }
}

impl Story {
    pub fn summary(&self) -> String {
        count(self.chapters.len(), "chapter", "chapters")
    }

    pub fn html(&self, target: Target) -> (String, String) {
        let nonce = random_hex();
        let pictures: usize = self.chapters.iter().map(|c| c.shots.len()).sum();
        let mut o = Out { html: String::new(), target, small: pictures > 48 };
        let title = esc(&self.title);
        let font = match (&o.target, web::font()) {
            (_, None) => String::new(),
            (Target::Page { .. }, Some((path, _))) => path,
            (Target::File { .. }, Some((_, data))) => format!("data:font/woff2;base64,{}", b64(data)),
        };
        let _ = write!(
            o.html,
            r#"<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><link rel="icon" href="data:,">"#
        );
        if matches!(o.target, Target::File { .. }) {
            // The file travels; whatever an agent wrote must stay harmless there too.
            let _ = write!(o.html, r#"<meta http-equiv="Content-Security-Policy" content="{}">"#, policy(&nonce, true));
        }
        let _ = write!(
            o.html,
            "<title>{title}</title><style>@font-face{{font-family:Story;src:url({font}) format('woff2');font-weight:400 700}}{}</style></head><body>",
            include_str!("story.css")
        );

        if let Target::Page { query, .. } = &o.target {
            let mut bar = String::from(r#"<nav class="bar"><span>Chapters by</span>"#);
            for (k, name, param) in [
                (Chapters::Milestone, "Milestone", "milestone"),
                (Chapters::Week, "Week", "week"),
                (Chapters::Month, "Month", "month"),
            ] {
                let on = if k == self.by { r#" aria-current="true""# } else { "" };
                let _ = write!(bar, r#"<a href="?{}&amp;by={param}"{on}>{name}</a>"#, esc(query));
            }
            let by = serde_json::to_value(self.by).unwrap();
            let _ = write!(
                bar,
                r#"<a class="save" href="?{}&amp;by={}&amp;save=1">Save as one file</a></nav>"#,
                esc(query),
                by.as_str().unwrap()
            );
            o.html.push_str(&bar);
        }

        o.html.push_str(r#"<header class="cover">"#);
        if let Some(c) = &self.cover {
            o.picture(c, "big");
        }
        let _ = write!(o.html, r#"<div><h1>{title}</h1><p>{}</p>"#, range(self.from, self.to));
        o.html.push_str(r#"<p class="who">"#);
        for (a, n) in self.agents.iter().take(8) {
            let _ = write!(o.html, r#"<span><i style="background:{}"></i>{} {n}</span>"#, color(a), esc(a));
        }
        o.html.push_str("</p></div></header><main>");
        for (n, c) in self.chapters.iter().enumerate() {
            o.chapter(c, n + 1);
        }
        let _ = write!(
            o.html,
            r#"</main><footer>{MADE} from {}</footer><script nonce="{nonce}">{}</script></body></html>"#,
            count(self.entries, "timeline entry", "timeline entries"),
            include_str!("story.js")
        );
        (o.html, nonce)
    }
}

pub fn policy(nonce: &str, file: bool) -> String {
    let own = if file { "data:" } else { "'self' data:" };
    format!(
        "default-src 'none'; img-src {own}; media-src {own}; font-src {own}; style-src 'unsafe-inline'; script-src 'nonce-{nonce}'; base-uri 'none'; form-action 'none'"
    )
}
