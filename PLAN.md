# Agent Project Timeline — research + build plan

Name: **Devreel** (`devreel` command), called Reel until version 0.5. Date: 2026-12-20.

## 1. Research verdict

No existing tool covers the full combo: multi-agent shared + rich media (image/video/audio) + Google-Photos-style timeline + tree/branch views. Pieces exist. Build new, borrow patterns.

Findings come from search-result summaries, not hands-on tests. Check a repo's README before depending on it.

| Tool | Has | Missing |
|---|---|---|
| [project-logbook](https://github.com/nowoandi/project-logbook) | Claude Code + Codex shared journal, chat + git log search, local | No media, no visual timeline |
| [ZeusApps.WorkLog](https://github.com/zeusapps/ZeusApps.WorkLog) | Windows MCP work journal, Codex + Claude | Text facts only |
| [codervisor/devlog](https://github.com/codervisor/devlog) | MCP + web UI + timeline visualization | Text/task oriented, no media gallery |
| [morapet/devlog](https://github.com/morapet/devlog) | MCP, 18 tools, attachments route | 18 tools = heavy schema cost; no gallery UI found |
| [claude-mem](https://github.com/sloki13/claude-mem), [basic-memory](https://raw.githubusercontent.com/basicmachines-co/basic-memory/main/README.md), Beads, ClawMem | Cross-session memory, some cross-agent | Memory for agents, not visual history for humans |
| [git-for-agents PR #21](https://github.com/GeraniumLabs/git-for-agents/pull/21) | Agents attach screenshots/video to changes via MCP, inline display | Attachment feature inside another product; merge status unknown |
| Session replayers ([replayline](https://github.com/mateussp97/replayline), [cc-replay](https://github.com/oh-namgyu/cc-replay), [Claudoscope](https://claudoscope.com/)) | Timeline of one agent session (tool calls, tokens) | Session scope, not project scope; Claude-only mostly |
| Game devlog tools ([DevLogger](https://github.com/TheWizardsCode/DevLogger), Godot Auto Screenshot) | Screenshots + commits for devlogs | Human-driven, no agent API |
| [Immich](https://deepwiki.com/immich-app/immich/3.5-timeline-and-asset-display), [photofield](https://github.com/SmilyOrg/photofield) | Reference for fast virtualized photo timeline + scrubber | Photo apps, no agent/project model |

Patterns to borrow: Immich scrubber + bucketed timeline, lukarn-style layout from known aspect ratios (no layout shift), Beads-style append-only log, media named so each file links to a log line.

## 2. Assumptions (correct if wrong)

1. "three branch view" means **tree view + branch view** (feature hierarchy, and git-style branch lanes). Confirmed.
2. Local-first. One machine first; LAN/cloud sync later.
3. Humans view in browser; agents never open the UI.

## 3. Architecture

```
agents ──► devreel CLI ─┐
agents ──► MCP ──────┼──► devreel daemon (127.0.0.1) ──► SQLite (WAL, FTS5) + content-addressed media
local LLM ► HTTP ────┘            │
git hooks ► CLI                   └──► Web UI (embedded, SSE live updates)
```

- **One daemon, sole writer.** CLI auto-starts it. Daemon down → CLI writes to spool folder, ingested on next start. No lost entries, no lock fights between agents.
- **Three doors, one API:** CLI (cheapest tokens, any agent with a shell), MCP stdio + streamable HTTP (Claude, Codex, Gemini, Cursor), plain HTTP POST (local models with weak tool calling).
- **Store:** `~/.devreel/projects/<id>/` → `devreel.db`, `media/<hash>`, `thumbs/`. Project id from git root commit, so all worktrees and all agents land in same timeline. Optional `.devreel.toml` pins id for non-git folders.
- **Stack (default):** Rust daemon (axum, rusqlite, rmcp, image + fast_image_resize), ffmpeg sidecar for video/audio, Svelte 5 UI embedded in binary. Single exe, no runtime install. Alternative: TypeScript on Bun, roughly a third faster to build, needs runtime, weaker single-binary story.

### Data model

- `entry`: id (short base32), ts, project, agent, model, session, kind (`note|milestone|decision|bug|fix|commit|release`), title, body (markdown), tags (path-like: `ui/inventory`), branch, commit, subject, parents[]
- `asset`: blake3 hash, mime, w, h, duration, thumbhash, caption, ocr/transcript text
- `entry_asset`, `link` (entry→entry, entry→URL/issue)
- FTS5 index over title, body, tags, caption, ocr, transcript

`subject` = stable key for "same thing over time" (e.g. `main-menu`). Powers before/after and time-lapse.

## 4. Token efficiency (design rules)

1. **Media by path, never base64.** Agent passes `shot.png`; daemon reads file. Media costs 0 tokens.
2. **Auto context.** Daemon infers project, branch, commit, agent, session from cwd, git, env, MCP clientInfo. Agent sends only what it alone knows.
3. **Tiny tool surface.** 4 MCP tools, total schema budget ≤ 400 tokens: `log`, `find`, `get`, `brief`.
4. **Terse replies.** Write returns id only. Reads return one line per entry, with `limit`, `fields`, `max_tokens`.
5. **Passive capture.** Git hooks (post-commit, post-merge) and optional session-end hook write entries with zero agent tokens.

```
devreel add "Inventory drag-drop works" -k milestone -t ui/inventory -m shot.png -m clip.mp4
→ e7k2

devreel find inventory --since 7d -n 5
→ e7k2 12-20 claude milestone ui/inventory "Inventory drag-drop works" +2
```

- `devreel brief` → ≤ 300-token project recap for session start: last milestones, open bugs, active branches.
- `get` returns captions + paths. Agent wanting to look at an image reads the 512px thumb, not the original.
- Targets: write ≤ 60 tokens in / ≤ 10 out.

## 5. Media pipeline

- Ingest ack < 50 ms; derivative work async in a job queue.
- Images: AVIF/WebP at 256 / 512 / 1600 px, thumbhash placeholder, dimensions stored up front.
- Video: poster frame, 3-second hover preview, scrub sprite sheet, HLS only if > 50 MB.
- Audio: waveform peaks JSON, optional local Whisper transcript.
- Text in images: optional local OCR into search index.
- Capture helpers: `devreel shot <window|url>`, `devreel rec <window> 10s`. Unity and Blender have their own scripts (`devreel recipe`).
- Dedupe by hash. Per-project quota + prune policy for originals.

## 6. UI

### Core
1. **Timeline** — justified grid grouped by day, virtualized, scrubber with month ticks and milestone flags, thumbhash fade-in, hover-play video, text entries as cards in same flow.
2. **Lightbox** — shared-element zoom from grid, filmstrip, entry text + commit + agent beside media.
3. **Search + filter** — one bar: free text plus chips `agent:` `kind:` `tag:` `branch:` `type:video` `since:`. Results keep timeline layout.
4. **Tree view** — tag hierarchy as collapsible tree; each node shows latest thumbnail, entry count, activity sparkline.
5. **Branch view** — git-graph lanes per branch, entries as nodes, merges drawn; toggle lanes to per-agent swimlanes.

### Extras
1. **Before/after slider** — any two entries sharing a `subject`.
2. **Time-lapse replay** — auto crossfade through all shots of a subject; whole-project "replay" with playhead moving along timeline.
3. **Activity heatmap** — calendar grid, colored by agent.
4. **Story mode** — auto-built scroll page per milestone/week; export HTML or MP4 for devlogs.
5. **Live mode** — new entries animate in via SSE; wall display for watching agents work.

Later: semantic search (local embeddings), feature river/stream graph, diff-linked entries, LAN sync.

Motion: View Transitions API for grid↔lightbox and view switches, FLIP for filter reflow, SVG for the branch graph, drawn only around the visible part (canvas turned out not to be needed). All honor `prefers-reduced-motion`.

## 7. Performance targets

- 100k entries: first paint < 300 ms, 60 fps scroll, scrubber jump < 100 ms.
- Timeline API returns day buckets (counts + aspect ratios) first, assets per bucket on demand.
- Search p95 < 50 ms at 100k entries.
- Daemon idle RAM < 50 MB.

## 8. Multi-agent

- Identity: `DEVREEL_AGENT` env or MCP clientInfo; model name optional.
- Setup: `devreel init` writes MCP config for Claude Code + Codex (Gemini and Cursor on request), adds a short text to `AGENTS.md` / `CLAUDE.md` telling agents when to log.
- Local models: one curl example in the snippet; no tool calling needed.
- Safety: bind 127.0.0.1, token for LAN, secret scrub on text. No media path allowlist, see section 11.

## 9. Phases

Estimates are for Claude building, testing included, without your review time. They are scaled from Phase 0, which took about 20 minutes. The first version of this plan said 3-4 weeks; that was wrong.

| # | Phase | Output | Est. |
|---|---|---|---|
| 0 | Spike | **Done**, see section 10 | about 20 min (actual) |
| 1 | Core | **Done**, see section 11 | about 40 min (actual) |
| 2 | Timeline UI | **Done**, see section 12 | about 30 min (actual) |
| 3 | Tree + branch | **Done**, see section 13 | about 20 min (actual) |
| 4 | Extras | **Done**, see section 14 | about 16 min (actual) |
| 5 | Integrations | **Done**, see section 15 | about 15 min (actual) |

Usable after phase 2.

## 10. Phase 0 results

Works: `devreel add`, `find`, `get`, `stop`; HTTP `POST /add`, `/find`, `/get`; daemon auto-start; offline queue.

| Target | Measured | |
|---|---|---|
| Write <= 60 tokens in | 17-38 (5 sample entries) | ok |
| Write <= 10 tokens out | 2-3 | ok |
| Ingest < 50 ms | text 10 ms, 2 MB image 22 ms, 50 MB video 46 ms (p95) | ok |
| Search p95 < 50 ms at 100k entries | most queries < 20 ms, very common word 45 ms, 2-letter prefix **59 ms** | one miss |
| Daemon idle RAM < 50 MB | 7 MB | ok |

- Tokens counted with OpenAI's o200k tokenizer. Claude counts differ; not measured.
- `find` costs about 20 tokens per entry. Same entry through curl: about 3x the CLI cost.
- The video test file was already stored, so it shows read + hash + copy + discard.
- Media is copied on `add`, so agents can overwrite `shot.png`.

## 11. Phase 1 results

New commands: `brief`, `rm`, `hook install|uninstall`, `mcp`, `status`, `get --full`.

| Target | Measured | |
|---|---|---|
| MCP tool list <= 400 tokens | 312, plus 36 for instructions | ok |
| `brief` <= 300 tokens | 296 with every section full and long titles | ok |
| Log call through MCP | 25 tokens in, 2-4 out | ok |
| `get` | about 120 tokens, half of it the file path | ok |
| Search p95 < 50 ms at 100k entries | word search under 6 ms (was up to 59), worst query 8 ms | ok |

| File | Answer | Previews ready |
|---|---|---|
| 4K PNG, 3.6 MB | 9 ms | 0.3 s |
| 1 min 1080p video, 497 MB | 260 ms | 2.4 s |
| 10 min MP3 | 6 ms | 0.8 s |

How it behaves:

- **Images:** WebP at 256 / 512 / 1600 px plus a blur placeholder. Phone photos are turned upright. `get` hands agents the 512 px version; `--full` gives the original.
- **Video:** poster, 3 s silent hover clip, scrub sheet of up to 40 frames. **Audio:** waveform data. Both need ffmpeg; without it entries still save, and previews are made once ffmpeg is there.
- **Git hook:** one entry per commit. Amend updates the same entry, rebase adds nothing. Existing hooks stay. Costs about 0.1 s per commit.
- **Bugs close themselves:** a `fix` entry that links a bug id takes the bug off `brief`.
- **Secrets:** well-known key shapes and `password=...` become `[secret]` in text. Keys visible inside screenshots are not caught.
- **Upgrades:** a newer `devreel` replaces an older running daemon by itself.

Changed from the plan:

1. **No media path allowlist.** The caller names its own project folder, so a list based on that folder stops nobody. Only image, video and audio files are accepted. Consequence: an agent in a read-restricted sandbox can get a copy of a media file outside its sandbox through devreel.
2. **WebP only, no AVIF:** AVIF encodes far slower for small previews.
3. **Not built:** HLS for big videos, speech-to-text, text recognition in images, storage quota.

Open:

1. Not tested inside a real Codex, Gemini, Cursor or local-model session. Tested with the official MCP client library and Codex's sandbox command.
2. Repos made from the same template or fork share a timeline until one gets a `.devreel.toml` with its own `id`.
3. Only tested on Windows.

## 12. Phase 2 results

New command: `devreel open` (`--print` gives only the address). The page is inside the `devreel` program; building it needs no Node.

Measured in headless Edge at 1440 x 900 with 100,000 entries, 48,000 of them with media, 1,500 different pictures:

| Target | Measured | |
|---|---|---|
| First paint < 300 ms | 40-52 ms, tiles with pictures after 207-234 ms | ok |
| 60 fps scrolling | 140-144 fps, 99% of frames under 8 ms, 5 of 2,842 over 20 ms | ok |
| Date jump < 100 ms | 55-61 ms, pictures after 62-68 ms | ok |
| Search, from key press to result | 210 ms, 130 of it waiting for more typing | ok |

The very first page load of a fresh browser showed tiles after 310 ms.

How it behaves:

- **Grid:** justified rows like a photo library, short days share a line, commits stack in one column. Sizes come with the index, so nothing shifts while loading.
- **Live:** new entries slide in. If you are scrolled down, your place holds and a "4 new entries" button appears.
- **Search:** text plus pills for media, kind, agent, time, tag, branch, subject. Typing `agent:codex ` makes a pill. The address holds the whole search, so it can be shared or bookmarked.
- **Lightbox:** zoom up to the original file, video with frame strip, audio waveform, arrow keys, details, links between bug and fix.
- **Safety:** other websites cannot read the timeline. Text from agents is cleaned, and pictures from the internet inside it are not loaded.

Found and fixed while testing:

1. A paused video in an open tab kept the daemon from stopping, which would also have blocked upgrades. It now stops after 2 s at most.
2. `find` with a misspelled kind answered "none". It now lists the valid kinds.

Open:

1. Checked only in Chromium browsers (Edge, built-in browser). Firefox and Safari are untested.
2. The page works on this computer only, not from a phone.
3. No pinch zoom on touch screens.

## 13. Phase 3 results

A switch in the header: Timeline, Tree, Branches. The address keeps the view, so it can be shared.

- **Tree:** tags with a slash become levels (`ui/menu` counts for `ui` too). Each row shows entry count, last activity, open bugs, activity over time and the latest pictures. Last worked on comes first. A click on a tag opens the timeline with that tag.
- **Branches:** one entry per line, one lane per branch, forks and merges as curves. A second switch makes one lane per agent. A click on a line filters to it.
- **Same place:** search, filters, live updates and the lightbox work in all views. Timeline and branches keep the same entry at the top, and pictures glide to their new place.
- **Hook:** `devreel hook install` now also logs merges, because `git merge` does not run post-commit. Run it once more in repos that already had the hook.

Where the lines come from:

1. Commits logged from now on store their parents, so forks and merges are the real ones.
2. Older commits have no parents. Merges are then found by title ("Merge branch 'x'"), and a branch starts at the newest older entry of the main branch, which is a guess.
3. Squash merges leave no trace in git, so no line is drawn for them.
4. With "Commits" switched off, merge lines disappear with the commits.

Measured in headless Edge, 1440 x 900, 100,000 entries, 326 branches, 323 merges:

| What | Measured |
|---|---|
| Branch view opened by address | first paint 116-292 ms, rows after 333-429 ms |
| Agent lanes opened by address | first paint 40-84 ms, rows after 269-308 ms |
| Tree opened by address | first paint 48-72 ms, rows after 261-283 ms |
| Switching views | 112-248 ms |
| Scrolling branches | 131-144 fps, 12 of 2,229 frames over 20 ms |
| Date jump in branches | 56-62 ms |

Found and fixed while testing: the query for open bugs took about 12 s with 100,000 entries (all inside the new tree), now the whole tree takes 0.12 s. `devreel brief` uses the same query.

Open: more than 24 branches reuse a colour and dash pattern, so the name is written on every line. Firefox and Safari are still untested.

## 14. Phase 4 results

- **Compare:** pictures and videos that share a `subject` get a "Compare" button in the lightbox (key `c`). Slide, fade or difference, a strip with all versions, and a play button that fades through them. The address keeps both sides.
- **Replay:** the play button in the header shows the project as a film, oldest first, with the current filters. Long projects are cut to 120 moments, releases and milestones first. Left open at its end, it shows what agents add, so it works as a wall display.
- **Save video:** writes the replay as MP4 (H.264, 1920 x 1080, 30 fps, no sound). The browser does it, so nothing is uploaded.
- **Activity:** fourth view. A calendar with entries per day, for everyone or one agent in that agent's colour. A click on a day opens the timeline there.
- **Story:** the book button opens a devlog page with chapters by milestone, week or month. "Save as one file" or `devreel story` writes one HTML file with pictures, clips and sounds inside, which works without Devreel or internet.

Agents: `devreel story [-o file] [--by auto|milestone|release|week|month|year] [--title] [-t tag] [--since]`. It prints one line, so it costs few tokens. It overwrites only files that are Devreel stories. The MCP tools are unchanged.

Measured in headless Edge, 1440 x 900:

| What | Measured |
|---|---|
| Activity opened by address, 100,000 entries | 222-249 ms |
| Replay ready, 100,000 entries | 47-50 ms |
| Replay playing | 99% of frames under 8 ms, worst 35-49 ms |
| Saving a 56 s video | 10 s, 9 MB |
| Story page, 81 entries / 100,000 entries | 2 ms / 366 ms on the server |
| `devreel story`, 81 entries | 0.17 s, 2.8 MB |

Open:

1. Saving video was tested only in Edge. It needs a browser that can encode video.
2. The saved video has no sound.
3. A story has at most 60 chapters. With more, Devreel asks for longer ones.
4. Firefox, Safari and touch pinch are still untested.

## 15. Phase 5 results

How to use it: [README.md](README.md) and [docs/recipes.md](docs/recipes.md).

- **`devreel init`:** one command per project. Writes the MCP files, `AGENTS.md` and `CLAUDE.md`, and installs the git hooks. Keeps what is in those files. Has `--dry-run` and `--remove`. Writes only inside the project folder.
- **Capture:** `devreel shot` for a window or web page, `devreel rec` for a window. Or in one step: `devreel add "Title" -m "shot:My Game"`, also through MCP. Never the whole screen.
- **Recipes:** `devreel recipe unity` and `devreel recipe blender` print a script that logs from inside the program. Blender also makes turntable clips.
- **MCP tool list:** still 4 tools, 1,387 characters with the new capture option.

Checked:

| What | Result |
|---|---|
| Codex 0.166 and Claude Code 2.1.352 | both list the server that `devreel init` wrote (separate test settings, no model was run) |
| Picture of a window, 1584 x 952, GPU content | 0.03 s |
| Recording the same window at 60 fps | 240 of 240 frames different, none missed |
| Picture of a web page, 2880 x 1800 | 3 s, 2 of them waiting for the page to settle |
| Blender 3.6, 4.2, 5.2 | picture, framed picture and turntable work; scene is put back |
| Unity 6000.3 | edit mode and play mode work, gamma and linear colour |
| Unity 2021.2 | script compiles; not run, that version has no license here |

Open:

1. Window capture and recording work on Windows only. Web pages should work on macOS and Linux too, but nothing was tested there.
2. Recordings have no sound.
3. Games in exclusive fullscreen were not tested. Borderless or windowed is the safe choice.
4. Gemini and Cursor files follow their usual format but were not tried with those programs.
5. No agent has used it in a real session yet.

## 16. Decisions

1. Stack: Rust (taken).
2. Media outside the repo, in `~/.devreel` (taken).
3. "three branch view" = tree view + branch view (confirmed, built in phase 3).
