//! Sole writer. Listens on 127.0.0.1 only.

use crate::{AddReq, BriefReq, Error, FindReq, GetReq, Result, client, ctx, derive, mcp, now_ms, store::Store, story::StoryReq, web};
use axum::{
    Json, Router,
    extract::{Query, Request, State, rejection::JsonRejection},
    http::{HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, mpsc},
    time::Duration,
};
use tokio::sync::{broadcast, watch};

pub const DEFAULT_PORT: u16 = 7340;
const MAX_BODY: usize = 2 << 20;

#[derive(Serialize, Deserialize)]
pub struct Info {
    pub port: u16,
    pub pid: u32,
}

pub fn info_file(home: &Path) -> PathBuf {
    home.join("daemon.json")
}

pub struct App {
    home: PathBuf,
    stores: Mutex<HashMap<String, Arc<Mutex<Store>>>>,
    paths: Mutex<ctx::PathCache>,
    pub stopping: watch::Sender<bool>,
    /// JSON for open pages: {"p": project} plus "hash" when a preview got ready.
    pub events: broadcast::Sender<String>,
    /// Assets queued or being worked on, as "project/hash".
    busy: Mutex<HashSet<String>>,
    /// Images, and ffmpeg work: a long video must not hold up screenshots.
    queues: [mpsc::Sender<(String, derive::Job)>; 2],
}

impl App {
    pub fn start(home: PathBuf) -> Arc<App> {
        let paths = Mutex::new(ctx::load_cache(&home));
        let (img, img_rx) = mpsc::channel();
        let (av, av_rx) = mpsc::channel();
        let (stores, busy) = Default::default();
        let app = Arc::new(App { home, stores, paths, stopping: watch::Sender::new(false), events: broadcast::Sender::new(256), busy, queues: [img, av] });
        for rx in [img_rx, av_rx] {
            let app = app.clone();
            std::thread::spawn(move || {
                for (project, job) in rx {
                    app.work(&project, &job);
                    app.busy.lock().unwrap().remove(&format!("{project}/{}", job.hash));
                }
            });
        }
        app
    }

    fn enqueue(&self, project: &str, jobs: Vec<derive::Job>) {
        let mut busy = self.busy.lock().unwrap();
        for j in jobs {
            if busy.insert(format!("{project}/{}", j.hash)) {
                let q = &self.queues[usize::from(!j.mime.starts_with("image/"))];
                let _ = q.send((project.into(), j));
            }
        }
    }

    /// Holds the store lock only for the short updates, not while decoding.
    fn work(&self, project: &str, job: &derive::Job) {
        let done = (|| -> Result<()> {
            let store = self.store(project)?;
            if !store.lock().unwrap().start_job(&job.hash)? {
                return Ok(());
            }
            let out = std::panic::catch_unwind(|| derive::run(job))
                .unwrap_or_else(|_| Err(derive::Fail::Broken("decoder crashed".into())));
            store.lock().unwrap().finish_job(&job.hash, &out)?;
            let _ = self.events.send(serde_json::json!({"p": project, "hash": job.hash}).to_string());
            Ok(())
        })();
        if let Err(e) = done {
            eprintln!("preview {}: {e}", job.hash);
        }
    }

    fn context(&self, cwd: &Path) -> Result<ctx::Ctx> {
        let mut paths = self.paths.lock().unwrap();
        let (c, fresh) = ctx::resolve(cwd, &paths)?;
        if let Some((k, v)) = fresh {
            paths.insert(k, v);
            write_atomic(&ctx::cache_file(&self.home), &serde_json::to_vec(&*paths).unwrap())?;
        }
        Ok(c)
    }

    fn changed(&self, project: &str) {
        let _ = self.events.send(serde_json::json!({"p": project}).to_string());
    }

    pub fn project_ids(&self) -> Vec<String> {
        let dirs = fs::read_dir(self.home.join("projects")).into_iter().flatten().flatten();
        dirs.filter(|d| d.path().join("devreel.db").is_file()).filter_map(|d| d.file_name().into_string().ok()).collect()
    }

    /// For ids that come from a URL: never creates a project, never leaves the projects folder.
    pub fn project_dir(&self, id: &str) -> Result<PathBuf> {
        let dir = self.home.join("projects").join(id);
        let safe = !id.is_empty() && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        if safe && dir.join("devreel.db").is_file() { Ok(dir) } else { crate::bad("no such project") }
    }

    pub fn existing(&self, id: &str) -> Result<Arc<Mutex<Store>>> {
        self.project_dir(id)?;
        self.store(id)
    }

    fn store(&self, project: &str) -> Result<Arc<Mutex<Store>>> {
        let mut stores = self.stores.lock().unwrap();
        if let Some(s) = stores.get(project) {
            return Ok(s.clone());
        }
        let s = Arc::new(Mutex::new(Store::open(&self.home.join("projects").join(project))?));
        stores.insert(project.into(), s.clone());
        drop(stores);
        let left = s.lock().unwrap().pending()?;
        self.enqueue(project, left);
        Ok(s)
    }

    pub fn add(&self, mut r: AddReq) -> Result<String> {
        r.normalize()?;
        r.ts.get_or_insert_with(now_ms);
        let c = match r.ctx.take() {
            Some(c) => c,
            None => self.context(&r.cwd)?,
        };
        let store = self.store(&c.project)?;
        let mut s = store.lock().unwrap();
        let id = s.add(&r, &c)?;
        if !r.media.is_empty() {
            let jobs = s.pending()?;
            drop(s);
            self.enqueue(&c.project, jobs);
        } else {
            drop(s);
        }
        self.changed(&c.project);
        Ok(id)
    }

    pub fn find(&self, r: FindReq) -> Result<String> {
        let c = self.context(&r.cwd)?;
        self.store(&c.project)?.lock().unwrap().find(&r)
    }

    /// First line = what is in it, rest = the page.
    pub fn story(&self, r: StoryReq) -> Result<String> {
        let c = self.context(&r.find.cwd)?;
        let (html, about) = web::story_file(self, &c.project, &r)?;
        Ok(format!("{about}\n{html}"))
    }

    pub fn get(&self, r: GetReq) -> Result<String> {
        let c = self.context(&r.cwd)?;
        self.store(&c.project)?.lock().unwrap().get(&r.id, r.full)
    }

    pub fn remove(&self, r: GetReq) -> Result<String> {
        let c = self.context(&r.cwd)?;
        let done = self.store(&c.project)?.lock().unwrap().remove(&r.id)?;
        self.changed(&c.project);
        Ok(done)
    }

    /// Address of this project's page, without host and port.
    pub fn page(&self, r: BriefReq) -> Result<String> {
        let c = self.context(&r.cwd)?;
        Ok(format!("/?p={}", c.project))
    }

    pub fn brief(&self, r: BriefReq) -> Result<String> {
        let c = self.context(&r.cwd)?;
        self.store(&c.project)?.lock().unwrap().brief()
    }

    fn status(&self) -> String {
        let ffmpeg = if derive::has_ffmpeg() { "found" } else { "missing: no video/audio previews" };
        format!(
            "devreel {} pid {}\npreviews waiting: {}\nffmpeg: {ffmpeg}",
            env!("CARGO_PKG_VERSION"),
            std::process::id(),
            self.busy.lock().unwrap().len()
        )
    }

    /// Entries written while the daemon was down. Files go only after the commit; the key
    /// makes a crash in between harmless.
    fn drain_spool(&self) {
        let dir = client::spool_dir(&self.home);
        let Ok(list) = fs::read_dir(&dir) else { return };
        for f in list.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "json")) {
            let Ok(raw) = fs::read(&f) else { continue };
            let done = match serde_json::from_slice::<AddReq>(&raw) {
                Ok(r) => {
                    let media: Vec<_> = r.media.iter().map(|m| m.path.clone()).collect();
                    self.add(r).map(|_| media)
                }
                Err(e) => Err(Error::Bad(e.to_string())),
            };
            match done {
                Ok(media) => {
                    let _ = fs::remove_file(&f);
                    for m in media.iter().filter(|m| m.starts_with(&dir)) {
                        let _ = fs::remove_file(m);
                    }
                }
                Err(Error::Bad(e)) => {
                    eprintln!("spool {}: {e}", f.display());
                    let _ = fs::rename(&f, f.with_extension("failed"));
                }
                Err(Error::Internal(e)) => eprintln!("spool {}: {e}; will retry", f.display()),
            }
        }
    }
}

pub fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension(format!("{}.tmp", crate::random_hex()));
    fs::write(&tmp, data)?;
    fs::rename(&tmp, path)
}

async fn run<R, F>(app: Arc<App>, body: std::result::Result<Json<R>, JsonRejection>, f: F) -> Response
where
    R: Send + 'static,
    F: FnOnce(&App, R) -> Result<String> + Send + 'static,
{
    let req = match body {
        Ok(Json(r)) => r,
        Err(e) => return (StatusCode::BAD_REQUEST, e.body_text()).into_response(),
    };
    match tokio::task::spawn_blocking(move || f(&app, req)).await {
        Ok(Ok(s)) => s.into_response(),
        Ok(Err(Error::Bad(e))) => (StatusCode::BAD_REQUEST, e).into_response(),
        Ok(Err(Error::Internal(e))) => {
            eprintln!("{e}");
            (StatusCode::INTERNAL_SERVER_ERROR, e).into_response()
        }
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

#[derive(Deserialize)]
struct McpQuery {
    cwd: Option<PathBuf>,
    agent: Option<String>,
}

async fn mcp_http(app: Arc<App>, q: McpQuery, msg: serde_json::Value) -> Response {
    let work = move || {
        let mut s = mcp::http_session(q.cwd, q.agent.clone())?;
        let r = mcp::handle(&msg, &mut s, &|c| match c {
            mcp::Call::Add(mut r) => {
                r.agent = r.agent.filter(|_| q.agent.is_some());
                app.add(*r)
            }
            mcp::Call::Find(r) => app.find(r),
            mcp::Call::Get(r) => app.get(r),
            mcp::Call::Brief(r) => app.brief(r),
        });
        Ok::<_, Error>(r)
    };
    match tokio::task::spawn_blocking(work).await {
        Ok(Ok(Some(v))) => Json(v).into_response(),
        Ok(Ok(None)) => StatusCode::ACCEPTED.into_response(),
        Ok(Err(e)) => (StatusCode::BAD_REQUEST, e.to_string()).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

/// `add` reads local files and the UI shows private screenshots, so other web pages must reach
/// neither. Browsers send Origin on cross-site POSTs and Sec-Fetch-Site on everything; the Host
/// check stops DNS rebinding. Following a link to the page itself is fine.
async fn guard(req: Request, next: Next) -> Response {
    // Read the body before any rejection: closing with unread data resets the connection on
    // Windows and the caller never sees the error text.
    let (parts, body) = req.into_parts();
    let Ok(body) = axum::body::to_bytes(body, MAX_BODY).await else {
        return (StatusCode::PAYLOAD_TOO_LARGE, "request over 2 MB; send media as file paths").into_response();
    };
    let req = Request::from_parts(parts, body.into());
    let h = req.headers();
    let host = h.get(header::HOST).and_then(|v| v.to_str().ok()).unwrap_or("");
    let name = host.rsplit_once(':').map_or(host, |(n, _)| n);
    let own = format!("http://{host}");
    let foreign_origin = h.get(header::ORIGIN).is_some_and(|o| o.as_bytes() != own.as_bytes());
    let foreign_fetch = h.get("sec-fetch-site").is_some_and(|s| s != "same-origin" && s != "none")
        && !(req.uri().path() == "/" && h.get("sec-fetch-mode").is_some_and(|m| m == "navigate"));
    let mut res = if foreign_origin || foreign_fetch || !["127.0.0.1", "localhost"].contains(&name) {
        (StatusCode::FORBIDDEN, "local agents only").into_response()
    } else {
        next.run(req).await
    };
    res.headers_mut().insert("cross-origin-resource-policy", HeaderValue::from_static("same-origin"));
    res.headers_mut().insert("x-content-type-options", HeaderValue::from_static("nosniff"));
    res.headers_mut().insert("referrer-policy", HeaderValue::from_static("no-referrer"));
    res.headers_mut().insert("x-devreel", HeaderValue::from_static(env!("CARGO_PKG_VERSION")));
    res
}

pub fn serve(home: PathBuf) -> Result<()> {
    fs::create_dir_all(&home)?;
    let lock = File::create(home.join("daemon.lock"))?;
    if lock.try_lock().is_err() {
        return Ok(()); // another daemon owns this home; several CLIs may race to start one
    }
    let port = std::env::var("DEVREEL_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(DEFAULT_PORT);
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build()?;
    rt.block_on(async {
        let l = match tokio::net::TcpListener::bind(("127.0.0.1", port)).await {
            Ok(l) => l,
            Err(_) => tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?, // taken: any free port
        };
        let app = App::start(home.clone());
        let info = Info { port: l.local_addr()?.port(), pid: std::process::id() };
        write_atomic(&info_file(&home), &serde_json::to_vec(&info).unwrap())?;

        let spool = app.clone();
        tokio::spawn(async move {
            loop {
                let a = spool.clone();
                let _ = tokio::task::spawn_blocking(move || a.drain_spool()).await;
                tokio::time::sleep(Duration::from_secs(30)).await;
            }
        });

        let router = Router::new()
            .route("/health", get(|| async { "ok" }).post(|| async { "ok" }))
            .route(
                "/status",
                post(|State(a): State<Arc<App>>| async move {
                    tokio::task::spawn_blocking(move || a.status()).await.unwrap_or_default()
                }),
            )
            .route("/brief", post(|State(a): State<Arc<App>>, b| run(a, b, |a, r| a.brief(r))))
            .route("/page", post(|State(a): State<Arc<App>>, b| run(a, b, |a, r| a.page(r))))
            .merge(web::routes())
            .route("/rm", post(|State(a): State<Arc<App>>, b| run(a, b, |a, r| a.remove(r))))
            .route("/mcp", post(|State(a): State<Arc<App>>, Query(q), Json(m)| mcp_http(a, q, m)))
            .route("/add", post(|State(a): State<Arc<App>>, b| run(a, b, |a, r| a.add(r))))
            .route("/find", post(|State(a): State<Arc<App>>, b| run(a, b, |a, r| a.find(r))))
            .route("/story", post(|State(a): State<Arc<App>>, b| run(a, b, |a, r| a.story(r))))
            .route("/get", post(|State(a): State<Arc<App>>, b| run(a, b, |a, r| a.get(r))))
            .route(
                "/stop",
                post(|State(a): State<Arc<App>>| async move {
                    a.stopping.send_replace(true);
                    "stopped"
                }),
            )
            .layer(middleware::from_fn(guard))
            .with_state(app.clone());
        let mut stop = app.stopping.subscribe();
        let mut late = app.stopping.subscribe();
        let server = axum::serve(l, router).with_graceful_shutdown(async move {
            let _ = stop.wait_for(|s| *s).await;
        });
        tokio::select! {
            r = server => r?,
            // A paused video in some tab holds its connection for as long as the tab is open.
            _ = async {
                let _ = late.wait_for(|s| *s).await;
                tokio::time::sleep(Duration::from_secs(2)).await;
            } => {}
        }
        fs::remove_file(info_file(&home))?;
        Ok(())
    })
}
