use clap::{Parser, Subcommand};
use devreel::{AddReq, BriefReq, FindReq, GetReq, MediaReq, Result, capture, client, ctx, daemon, hook, mcp, setup, story::{self, Chapters, StoryReq}};
use std::{io::Read, path::PathBuf, process::ExitCode};

/// Shared project timeline for AI agents
#[derive(Parser)]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Log an entry; prints its id
    Add {
        title: String,
        /// note|milestone|decision|bug|fix|commit|release
        #[arg(short, long, default_value = "note")]
        kind: String,
        /// Tag path like ui/inventory; repeat or comma-separate
        #[arg(short, long)]
        tag: Vec<String>,
        /// Image, video or audio file, or "shot:<window title or URL>", "rec:5s <window title>"; repeatable
        #[arg(short, long)]
        media: Vec<String>,
        /// Caption for the media file at the same position
        #[arg(short, long)]
        caption: Vec<String>,
        /// Markdown detail; - reads stdin
        #[arg(short, long, default_value = "")]
        body: String,
        /// Stable name of the thing shown, for before/after
        #[arg(short, long)]
        subject: Option<String>,
        /// Related entry id or URL; repeatable
        #[arg(short, long)]
        link: Vec<String>,
        #[arg(long)]
        agent: Option<String>,
    },
    /// Search entries, newest first
    Find {
        text: Vec<String>,
        #[arg(short, long)]
        kind: Option<String>,
        #[arg(short, long)]
        tag: Option<String>,
        #[arg(short, long)]
        subject: Option<String>,
        #[arg(long)]
        agent: Option<String>,
        #[arg(long)]
        branch: Option<String>,
        /// image|video|audio
        #[arg(short, long)]
        media: Option<String>,
        /// 30m, 12h, 7d, 2w or YYYY-MM-DD
        #[arg(long)]
        since: Option<String>,
        #[arg(short = 'n', long, default_value_t = 10)]
        limit: usize,
    },
    /// Show one entry; big images come as small previews
    Get {
        id: String,
        /// Original media files
        #[arg(long)]
        full: bool,
    },
    /// Project recap for the start of a session
    Brief,
    /// Open this project's timeline in the browser
    Open {
        /// Only print the address
        #[arg(long)]
        print: bool,
    },
    /// Write a devlog page: one HTML file with pictures, clips and before/after
    Story {
        /// Where to write it
        #[arg(short, long, default_value = "story.html")]
        out: PathBuf,
        /// What ends a chapter
        #[arg(long, value_enum, default_value_t)]
        by: Chapters,
        #[arg(long)]
        title: Option<String>,
        #[arg(short, long)]
        tag: Option<String>,
        /// 30m, 12h, 7d, 2w or YYYY-MM-DD
        #[arg(long)]
        since: Option<String>,
    },
    /// Save a picture of a window or web page; prints the file
    Shot {
        /// Window title (or part of it), program name, or web address
        #[arg(required_unless_present = "list", default_value = "")]
        what: String,
        /// Show open windows instead
        #[arg(long)]
        list: bool,
        #[arg(short, long)]
        out: Option<PathBuf>,
        /// Page size, for web addresses
        #[arg(long, default_value = "1440x900", value_parser = capture::size)]
        size: (u32, u32),
        /// Time the page gets to load and settle
        #[arg(long, default_value = "2s", value_parser = capture::secs)]
        wait: f64,
    },
    /// Record a window without sound; prints the file
    Rec {
        /// Window title (or part of it) or program name
        what: String,
        #[arg(short, long, default_value = "5s", value_parser = capture::secs)]
        duration: f64,
        #[arg(long, default_value_t = 30, value_parser = clap::value_parser!(u32).range(1..=60))]
        fps: u32,
        #[arg(short, long)]
        out: Option<PathBuf>,
    },
    /// Connect this project's agents: MCP, AGENTS.md, CLAUDE.md, git hooks
    Init {
        /// Default: claude, codex, and gemini or cursor if the project uses them
        #[arg(long = "for", value_enum, value_delimiter = ',')]
        agents: Vec<setup::Agent>,
        /// Only show what would change
        #[arg(long)]
        dry_run: bool,
        /// Take everything out again; the timeline stays
        #[arg(long)]
        remove: bool,
    },
    /// Print a script that logs from inside Unity or Blender
    Recipe {
        app: Recipe,
        /// Write it to this file
        #[arg(short, long)]
        out: Option<PathBuf>,
    },
    /// Delete an entry and its unshared media for good
    Rm { id: String },
    /// Log every git commit of this repo: install|uninstall
    Hook { action: HookAction },
    /// Log the current commit (the hook calls this)
    #[command(hide = true)]
    Commit {
        #[arg(long)]
        merge: bool,
    },
    /// MCP server on stdio
    Mcp,
    /// Daemon version, waiting previews, ffmpeg
    Status,
    /// Stop the background daemon
    Stop,
    /// Run the daemon in the foreground (started automatically when needed)
    Serve,
}

#[derive(Clone, clap::ValueEnum)]
enum HookAction {
    Install,
    Uninstall,
}

#[derive(Clone, clap::ValueEnum)]
enum Recipe {
    Unity,
    Blender,
}

/// Files are written to a given place, or to a temp folder that is tidied after a day.
fn target(out: Option<PathBuf>, ext: &str) -> Result<PathBuf> {
    match out {
        Some(p) => Ok(std::path::absolute(p)?),
        None => capture::temp(ext),
    }
}

fn run(cmd: Cmd) -> Result<String> {
    let home = ctx::home()?;
    let cwd = std::env::current_dir()?;
    match cmd {
        Cmd::Add { title, kind, tag, media, caption, body, subject, link, agent } => {
            if caption.len() > media.len() {
                return devreel::bad("more captions than media files");
            }
            let body = if body == "-" {
                let mut s = String::new();
                std::io::stdin().read_to_string(&mut s)?;
                s
            } else {
                body
            };
            let mut captions = caption.into_iter();
            let media = media
                .into_iter()
                .map(|p| {
                    let path = capture::media_path(&cwd, &p);
                    Ok(MediaReq { path, caption: captions.next().unwrap_or_default() })
                })
                .collect::<Result<_>>()?;
            let who = ctx::who();
            client::add(
                &home,
                AddReq {
                    cwd,
                    title,
                    kind: Some(kind),
                    body,
                    tags: tag,
                    subject,
                    media,
                    links: link,
                    agent: Some(agent.unwrap_or(who.agent)),
                    model: who.model,
                    session: who.session,
                    ..Default::default()
                },
            )
        }
        Cmd::Find { text, kind, tag, subject, agent, branch, media, since, limit } => client::call(
            &home,
            "/find",
            &FindReq {
                cwd,
                text: text.join(" "),
                kind,
                tag,
                agent,
                branch,
                subject,
                media,
                since,
                limit: Some(limit),
                hide_commits: false,
            },
        ),
        Cmd::Get { id, full } => client::call(&home, "/get", &GetReq { cwd, id, full }),
        Cmd::Brief => client::call(&home, "/brief", &BriefReq { cwd }),
        Cmd::Open { print } => client::open(&home, cwd, print),
        Cmd::Story { out, by, title, tag, since } => {
            // Never over a page somebody wrote by hand.
            if out.exists() && !std::fs::read_to_string(&out).is_ok_and(|s| s.contains(story::MADE)) {
                return devreel::bad(format!("{} exists and is not a story; use -o", out.display()));
            }
            let find = FindReq { cwd, tag, since, ..Default::default() };
            let got = client::call(&home, "/story", &StoryReq { find, by, title })?;
            let (about, page) = got.split_once('\n').unwrap_or(("", &got));
            std::fs::write(&out, page)?;
            let out = std::path::absolute(&out)?;
            Ok(format!("{} ({about}, {:.1} MB)", out.display(), page.len() as f64 / 1e6))
        }
        Cmd::Shot { list: true, .. } => capture::window::list(),
        Cmd::Shot { what, out, size: (width, height), wait, .. } => {
            let out = target(out, "png")?;
            let wait = std::time::Duration::from_secs_f64(wait);
            capture::shot(&what, &cwd, &out, &capture::Page { width, height, wait })?;
            Ok(out.display().to_string())
        }
        Cmd::Rec { what, duration, fps, out } => {
            let out = target(out, "mp4")?;
            capture::rec(&what, &cwd, &out, duration, fps)?;
            Ok(out.display().to_string())
        }
        Cmd::Init { agents, dry_run, remove } => setup::run(&home, &cwd, &agents, dry_run, remove),
        Cmd::Recipe { app, out } => {
            let text = match app {
                Recipe::Unity => include_str!("../recipes/Devreel.cs"),
                Recipe::Blender => include_str!("../recipes/devreel_blender.py"),
            };
            let Some(out) = out else { return Ok(text.trim_end().into()) };
            if out.exists() && !std::fs::read_to_string(&out).is_ok_and(|s| s.contains("Logs to the Devreel timeline")) {
                return devreel::bad(format!("{} exists and is something else", out.display()));
            }
            if let Some(dir) = out.parent() {
                std::fs::create_dir_all(dir)?;
            }
            std::fs::write(&out, text)?;
            Ok(format!("wrote {}", out.display()))
        }
        Cmd::Rm { id } => client::call(&home, "/rm", &GetReq { cwd, id, full: false }),
        Cmd::Hook { action: HookAction::Install } => hook::install(&cwd),
        Cmd::Hook { action: HookAction::Uninstall } => hook::uninstall(&cwd),
        Cmd::Commit { merge } => hook::commit(&home, cwd, merge),
        Cmd::Mcp => mcp::stdio(&home),
        Cmd::Status => client::call(&home, "/status", &()),
        Cmd::Stop => client::stop(&home),
        Cmd::Serve => daemon::serve(home).map(|_| String::new()),
    }
}

fn main() -> ExitCode {
    match run(Cli::parse().cmd) {
        Ok(s) => {
            if !s.is_empty() {
                println!("{s}");
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}
