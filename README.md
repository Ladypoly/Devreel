# Devreel

A shared, visual timeline of your project, written by the AI agents that build it. Claude, Codex, Gemini, Cursor and local models log text, pictures, clips and sound into one place. You look at it in the browser like a photo library.

Everything stays on your computer.

## Set up

1. Install Rust from [rustup.rs](https://rustup.rs) if you do not have it. Install ffmpeg too: video and audio previews and recording need it.
2. Install Devreel:

   ```
   cargo install --git https://github.com/Ladypoly/Devreel --locked
   ```

3. In your game or app folder:

   ```
   devreel init
   ```

4. Restart your agents there. Claude Code asks once to allow the server. Codex reads it only in projects you have marked as trusted.
5. See the timeline:

   ```
   devreel open
   ```

`devreel init --dry-run` shows the changes first. `devreel init --remove` takes them out again and keeps the timeline.

### What `devreel init` writes

| File | For |
|---|---|
| `.mcp.json` | Claude Code |
| `.codex/config.toml` | Codex |
| `.gemini/settings.json`, `.cursor/mcp.json` | Gemini and Cursor, if the project uses them or with `--for gemini,cursor` |
| `AGENTS.md`, `CLAUDE.md` | a short text that tells agents when to log |
| git hooks `post-commit`, `post-merge` | commits log themselves, no tokens |
| `.devreel.toml` | only without git: keeps the timeline if the folder moves |

What was in those files stays. If `devreel` is not on PATH, the MCP files hold the full path on your PC; do not commit them like that.

## Log something

```
devreel add "Inventory drag and drop works" -k milestone -t ui/inventory -m shot.png
devreel add "Menu redesign" -s main-menu -m "shot:My Game"
devreel add "Menu redesign" -s main-menu -m shot:http://localhost:5173
devreel add "Boss fight" -k milestone -m "rec:8s My Game"
```

| Option | Meaning |
|---|---|
| `-k` | note, milestone, decision, bug, fix, release |
| `-t` | tag path such as `level/cave`; the tree view is built from it |
| `-s` | stable name of the thing shown; the same name later gives before/after |
| `-m` | file, or `shot:` and `rec:` to capture now; repeatable |
| `-b` | more text in Markdown; `-` reads it from stdin |
| `-l` | related entry or web address; a fix links its bug |

Files are copied, so the original may be deleted.

## Look back

| Command | Gives |
|---|---|
| `devreel brief` | short recap for the start of a session |
| `devreel find boss --since 7d` | one line per entry |
| `devreel get <id>` | one entry with paths of its pictures |
| `devreel open` | the timeline: search, tree, branches, activity, replay |
| `devreel story` | one HTML file as devlog, works offline |
| `devreel rm <id>` | deletes an entry and its files for good |

## Capture

```
devreel shot --list
devreel shot "My Game" -o menu.png
devreel shot http://localhost:5173 --size 1280x720 --wait 4s
devreel rec "My Game" -d 10 --fps 60
```

- **Windows of programs:** Windows only for now. The window may be covered by others, but not minimised. Devreel never takes the whole screen.
- **Web pages:** uses Chrome or Edge in the background with an empty profile, so pages that need your sign-in show their sign-in page. Set `DEVREEL_BROWSER` for another Chromium browser.
- **Recording:** no sound, at most 120 seconds.

Unity, Blender and local models: see [docs/recipes.md](docs/recipes.md).

## Good to know

- The data is in `~/.devreel`, one folder per project. Copy it to back up. Set `DEVREEL_HOME` to keep it elsewhere.
- A background program on `127.0.0.1:7340` does the writing. It starts by itself; `devreel stop` ends it. Other websites cannot read it.
- All git worktrees of a repo share one timeline.
- Keys and passwords of well-known shapes are removed from text. Pictures are not checked: look before you share a story.

## If something is off

| You see | Do |
|---|---|
| Agent does not find `devreel` | open a new terminal, or restart the agent app, so it sees the new PATH |
| `queued` instead of an id | the background program could not start (sandbox). Run `devreel brief` once outside it; the entry is then added |
| No video previews | `devreel status` says if ffmpeg is found; set `DEVREEL_FFMPEG` to its folder |
| `windows match; use more of the title` | copy the full title from `devreel shot --list` |
| Entries by `unknown` | set `DEVREEL_AGENT` to the agent's name |

## Work on Devreel itself

```
cargo test --release
cargo install --path . --locked
```

The tests need ffmpeg, and Chrome or Edge. The web page is in `ui/`; its built files in `ui/dist` are part of the repo, so installing needs no Node. After a change there, run `npm ci` and `npm run build` in `ui/`.

How it is built, and what was measured: [PLAN.md](PLAN.md).

## License

[MIT](LICENSE). The parts below keep their own licenses.

### Third-party parts in the web page

`ui/dist` contains [Svelte](https://github.com/sveltejs/svelte) and [marked](https://github.com/markedjs/marked) (MIT), [DOMPurify](https://github.com/cure53/DOMPurify) (Apache-2.0 or MPL-2.0), [Mediabunny](https://github.com/Vanilagy/mediabunny) (MPL-2.0, unchanged) and the font [Instrument Sans](https://github.com/Instrument/instrument-sans) (OFL-1.1). Their source is at these links.
