//! The UI and everything it loads.

use crate::{
    Error, FindReq, Result, bad,
    daemon::App,
    derive,
    store::Store,
    story::{self, Chapters, StoryReq, Target},
    view::By,
};
use axum::{
    Router,
    body::Body,
    extract::{Path, Query, RawQuery, Request, State},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response, Sse, sse::Event},
    routing::get,
};
use include_dir::{Dir, include_dir};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{convert::Infallible, sync::Arc};
use tokio::sync::broadcast::error::RecvError;
use tower::ServiceExt;
use tower_http::services::ServeFile;

static UI: Dir = include_dir!("$CARGO_MANIFEST_DIR/ui/dist");

type S = State<Arc<App>>;

pub fn routes() -> Router<Arc<App>> {
    Router::new()
        .route("/", get(|| async { page("index.html") }))
        .route("/assets/{file}", get(|Path(f): Path<String>| async move { page(&format!("assets/{f}")) }))
        .route("/api/projects", get(|State(a): S| json_of(a, |a| Ok(projects(a)?.to_string()))))
        .route(
            "/api/index",
            get(|State(a): S, Query(q): Query<View>| {
                let by = q.lanes;
                json_of(a, move |a| with(a, &q.p.clone(), |s| s.index(&q.into(), by)))
            }),
        )
        .route(
            "/api/tree",
            get(|State(a): S, Query(q): Query<View>| {
                json_of(a, move |a| with(a, &q.p.clone(), |s| Ok(s.tree(&q.into())?.to_string())))
            }),
        )
        .route("/api/items", get(|State(a): S, Query(q): Query<Items>| json_of(a, move |a| items(a, q))))
        .route(
            "/api/entry",
            get(|State(a): S, Query(q): Query<One>| {
                json_of(a, move |a| with(a, &q.p, |s| Ok(s.entry(&q.id)?.to_string())))
            }),
        )
        .route(
            "/api/facets",
            get(|State(a): S, Query(q): Query<Project>| json_of(a, move |a| with(a, &q.p, |s| Ok(s.facets()?.to_string())))),
        )
        .route(
            "/api/versions",
            get(|State(a): S, Query(q): Query<Versions>| {
                json_of(a, move |a| with(a, &q.p, |s| Ok(s.versions(&q.subject)?.to_string())))
            }),
        )
        .route("/story", get(story_page))
        .route("/api/events", get(events))
        .route("/media/{project}/{hash}", get(original))
        .route("/thumb/{project}/{file}", get(thumb))
}

#[derive(Deserialize)]
struct Project {
    p: String,
}

#[derive(Deserialize)]
struct One {
    p: String,
    id: String,
}

#[derive(Deserialize)]
struct Versions {
    p: String,
    subject: String,
}

#[derive(Deserialize)]
struct StoryOpts {
    #[serde(default)]
    by: Chapters,
    save: Option<String>,
}

#[derive(Deserialize)]
struct Items {
    p: String,
    /// comma-separated entry numbers
    s: String,
}

#[derive(Deserialize)]
struct View {
    p: String,
    #[serde(default)]
    text: String,
    kind: Option<String>,
    tag: Option<String>,
    agent: Option<String>,
    branch: Option<String>,
    subject: Option<String>,
    media: Option<String>,
    since: Option<String>,
    hide_commits: Option<String>,
    lanes: Option<By>,
}

impl From<View> for FindReq {
    fn from(v: View) -> FindReq {
        FindReq {
            text: v.text,
            kind: v.kind,
            tag: v.tag,
            agent: v.agent,
            branch: v.branch,
            subject: v.subject,
            media: v.media,
            since: v.since,
            hide_commits: v.hide_commits.is_some(),
            ..Default::default()
        }
    }
}

async fn json_of(app: Arc<App>, f: impl FnOnce(&App) -> Result<String> + Send + 'static) -> Response {
    match tokio::task::spawn_blocking(move || f(&app)).await {
        Ok(Ok(s)) => {
            ([(header::CONTENT_TYPE, "application/json"), (header::CACHE_CONTROL, "no-store")], s).into_response()
        }
        Ok(Err(Error::Bad(e))) => (StatusCode::BAD_REQUEST, e).into_response(),
        Ok(Err(Error::Internal(e))) => (StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

fn with<T>(a: &App, project: &str, f: impl FnOnce(&Store) -> Result<T>) -> Result<T> {
    let s = a.existing(project)?;
    let s = s.lock().unwrap();
    f(&s)
}

/// The story as one file that needs nothing else.
pub fn story_file(a: &App, project: &str, r: &StoryReq) -> Result<(String, String)> {
    // Reading the pictures takes a while; agents can log meanwhile.
    let s = with(a, project, |s| story::collect(s, r))?;
    let (html, _) = s.html(Target::File { thumbs: &a.project_dir(project)?.join("thumbs") });
    Ok((html, s.summary()))
}

async fn story_page(State(a): S, Query(q): Query<View>, Query(o): Query<StoryOpts>, RawQuery(raw): RawQuery) -> Response {
    let made = tokio::task::spawn_blocking(move || {
        let project = q.p.clone();
        let r = StoryReq { find: q.into(), by: o.by, title: None };
        if o.save.is_some() {
            return Ok((story_file(&a, &project, &r)?.0, None, project));
        }
        // Links on the page keep the filters.
        let raw = raw.unwrap_or_default();
        let query = raw.split('&').filter(|p| !p.starts_with("by=") && !p.starts_with("save=")).collect::<Vec<_>>().join("&");
        let s = with(&a, &project, |s| story::collect(s, &r))?;
        let (html, nonce) = s.html(Target::Page { project: &project, query: &query });
        Ok::<_, Error>((html, Some(nonce), project))
    });
    match made.await {
        Ok(Ok((html, nonce, project))) => {
            let mut res = html.into_response();
            let h = res.headers_mut();
            let mut set = |k, v: String| h.insert(k, HeaderValue::try_from(v).expect("plain text"));
            set(header::CONTENT_TYPE, "text/html; charset=utf-8".into());
            set(header::CACHE_CONTROL, "no-store".into());
            match nonce {
                Some(n) => set(header::CONTENT_SECURITY_POLICY, story::policy(&n, false) + "; frame-ancestors 'none'"),
                None => set(header::CONTENT_DISPOSITION, format!("attachment; filename=\"{project}-story.html\"")),
            };
            res
        }
        Ok(Err(Error::Bad(e))) => (StatusCode::BAD_REQUEST, e).into_response(),
        Ok(Err(e)) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

/// Address and bytes of the Latin font.
pub fn font() -> Option<(String, &'static [u8])> {
    let f = UI.get_dir("assets")?.files().find(|f| {
        let n = f.path().file_name().and_then(|n| n.to_str()).unwrap_or("");
        n.contains("latin-wght") && n.ends_with(".woff2")
    })?;
    Some((format!("/assets/{}", f.path().file_name()?.to_str()?), f.contents()))
}

fn projects(a: &App) -> Result<Value> {
    let mut out = vec![];
    for id in a.project_ids() {
        // One damaged project must not hide the others.
        match with(a, &id, |s| s.card()) {
            Ok(Some(mut c)) => {
                c["id"] = json!(id);
                out.push(c);
            }
            Ok(None) => {}
            Err(e) => eprintln!("project {id}: {e}"),
        }
    }
    out.sort_by_key(|c| -c["last"].as_i64().unwrap_or(0));
    Ok(Value::Array(out))
}

fn items(a: &App, q: Items) -> Result<String> {
    let seqs: Vec<i64> = q.s.split(',').filter_map(|s| s.parse().ok()).collect();
    with(a, &q.p, |s| Ok(s.items(&seqs)?.to_string()))
}

/// Tells open pages what changed. Ends when the daemon stops, else `devreel stop` would wait forever.
async fn events(State(a): S) -> impl IntoResponse {
    let state = (a.events.subscribe(), a.stopping.subscribe());
    let stream = futures_util::stream::unfold(state, |(mut ev, mut stop)| async move {
        let data = tokio::select! {
            _ = stop.wait_for(|s| *s) => return None,
            e = ev.recv() => match e {
                Ok(e) => e,
                Err(RecvError::Lagged(_)) => "{}".into(), // missed some: reload all
                Err(RecvError::Closed) => return None,
            },
        };
        Some((Ok::<_, Infallible>(Event::default().data(data)), (ev, stop)))
    });
    Sse::new(stream).keep_alive(Default::default())
}

fn is_hash(h: &str) -> bool {
    h.len() == 32 && h.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

async fn original(State(a): S, Path((project, hash)): Path<(String, String)>, req: Request) -> Response {
    let found = tokio::task::spawn_blocking(move || {
        if !is_hash(&hash) {
            return bad("not a media hash");
        }
        with(&a, &project, |s| s.original(&hash))
    });
    match found.await {
        Ok(Ok(Some((path, mime)))) => file(path, &mime, req).await,
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn thumb(State(a): S, Path((project, name)): Path<(String, String)>, req: Request) -> Response {
    const KINDS: [(&str, &str); 6] = [
        ("256.webp", "image/webp"),
        ("512.webp", "image/webp"),
        ("1600.webp", "image/webp"),
        ("sprite.webp", "image/webp"),
        ("hover.mp4", "video/mp4"),
        ("peaks.json", "application/json"),
    ];
    let hit = name.split_once('-').and_then(|(hash, suffix)| {
        let (_, mime) = KINDS.iter().find(|(s, _)| *s == suffix)?;
        is_hash(hash).then_some((hash, suffix, *mime))
    });
    match (hit, a.project_dir(&project)) {
        (Some((hash, suffix, mime)), Ok(dir)) => {
            file(derive::thumb_path(&dir.join("thumbs"), hash, suffix), mime, req).await
        }
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

/// Supports ranges, which browsers need to seek in video.
async fn file(path: std::path::PathBuf, mime: &str, req: Request) -> Response {
    let Ok(mime) = mime.parse() else { return StatusCode::NOT_FOUND.into_response() };
    let mut res = match ServeFile::new_with_mime(path, &mime).oneshot(req).await {
        Ok(r) => r.map(Body::new),
        Err(e) => match e {},
    };
    let h = res.headers_mut();
    if h.contains_key(header::CONTENT_LENGTH) && h.contains_key(header::CONTENT_TYPE) {
        // Names are content hashes, so a file never changes.
        h.insert(header::CACHE_CONTROL, HeaderValue::from_static("private, max-age=31536000, immutable"));
    } else {
        h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    // An svg opened on its own could run scripts; this stops it.
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'none'; style-src 'unsafe-inline'; img-src data:; media-src 'self'; sandbox"),
    );
    res
}

fn page(name: &str) -> Response {
    let Some(f) = UI.get_file(name) else { return StatusCode::NOT_FOUND.into_response() };
    let (mime, cache) = match name.rsplit('.').next().unwrap_or("") {
        "html" => ("text/html; charset=utf-8", "no-cache"),
        "js" => ("text/javascript", "max-age=31536000, immutable"),
        "css" => ("text/css", "max-age=31536000, immutable"),
        "woff2" => ("font/woff2", "max-age=31536000, immutable"),
        "svg" => ("image/svg+xml", "max-age=31536000, immutable"),
        _ => ("application/octet-stream", "no-cache"),
    };
    (
        [
            (header::CONTENT_TYPE, mime),
            (header::CACHE_CONTROL, cache),
            (
                header::CONTENT_SECURITY_POLICY,
                "default-src 'self'; img-src 'self' data: blob:; style-src 'self' 'unsafe-inline'; frame-ancestors 'none'; base-uri 'none'",
            ),
        ],
        f.contents(),
    )
        .into_response()
}
