//! Git hooks: every commit and merge becomes an entry, at no token cost.

use crate::{AddReq, MAX_TITLE, Result, bad, client, ctx};
use std::{
    fs,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};

pub const START: &str = "# >>> devreel";
pub const END: &str = "# <<< devreel";

/// `git merge` makes its commit without running post-commit.
const HOOKS: [(&str, &str); 2] = [("post-commit", "commit"), ("post-merge", "commit --merge")];

fn line(cmd: &str) -> Result<String> {
    let exe = std::env::current_exe()?.to_string_lossy().replace('\\', "/");
    Ok(format!("\"{exe}\" {cmd} >/dev/null 2>&1 || :"))
}

fn hook_dir(cwd: &Path) -> Result<PathBuf> {
    let Some((_, common)) = ctx::git_dirs_above(cwd) else { return bad("not inside a git repo") };
    if let Some(p) = ctx::git_out(cwd, &["config", "core.hooksPath"]) {
        return bad(format!(
            "this repo keeps its hooks in {p} (core.hooksPath), often shared or generated. \
             Add these lines yourself.\npost-commit: {}\npost-merge: {}",
            line(HOOKS[0].1)?,
            line(HOOKS[1].1)?
        ));
    }
    Ok(common.join("hooks"))
}

pub fn install(cwd: &Path) -> Result<String> {
    let dir = hook_dir(cwd)?;
    // Both are checked before either is written.
    let mut new = vec![];
    for (name, cmd) in HOOKS {
        let file = dir.join(name);
        let old = match fs::read_to_string(&file) {
            Ok(s) => strip(&s),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => "#!/bin/sh\n".into(),
            Err(e) => return Err(e.into()),
        };
        let (first, rest) = old.split_once('\n').unwrap_or((&old, ""));
        if !(first.starts_with("#!") && first.trim_end().ends_with("sh")) {
            return bad(format!("{} is not a shell script; call this from it:\n{}", file.display(), line(cmd)?));
        }
        // Right after the shebang: an `exit` further down must not skip it.
        new.push((file, format!("{first}\n{START}\n{}\n{END}\n{rest}", line(cmd)?)));
    }
    fs::create_dir_all(&dir)?;
    for (file, text) in &new {
        fs::write(file, text)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(file, fs::Permissions::from_mode(0o755))?;
        }
    }
    Ok(format!("installed: post-commit and post-merge in {}", dir.display()))
}

pub fn uninstall(cwd: &Path) -> Result<String> {
    let dir = hook_dir(cwd)?;
    let mut found = false;
    for (name, _) in HOOKS {
        let file = dir.join(name);
        let Ok(old) = fs::read_to_string(&file) else { continue };
        let new = strip(&old);
        if new == old {
            continue;
        }
        found = true;
        if new.trim() == "#!/bin/sh" {
            fs::remove_file(&file)?;
        } else {
            fs::write(&file, new)?;
        }
    }
    Ok(if found { "removed" } else { "not installed" }.into())
}

fn strip(s: &str) -> String {
    match (s.find(START), s.find(END)) {
        (Some(a), Some(b)) if a < b => {
            let after = &s[b + END.len()..];
            format!("{}{}", &s[..a], after.strip_prefix("\r\n").or(after.strip_prefix('\n')).unwrap_or(after))
        }
        _ => s.into(),
    }
}

/// Called by the hooks. Logs HEAD; with `merge` only if it is a merge commit, because a
/// fast-forward brings in commits that are logged already or were made elsewhere.
pub fn commit(home: &Path, cwd: PathBuf, merge: bool) -> Result<String> {
    let Some((git, _)) = ctx::git_dirs_above(&cwd) else { return bad("not inside a git repo") };
    if git.join("rebase-merge").exists() || git.join("rebase-apply").exists() {
        return Ok(String::new()); // replayed commits are already on the timeline
    }
    let Some(raw) = ctx::git_out(&cwd, &["log", "-1", "--shortstat", "--format=%H%x00%P%x00%ct%x00%s%x00%b%x00"]) else {
        return bad("no commit yet");
    };
    let p: Vec<&str> = raw.splitn(6, '\0').collect();
    let [sha, parents, time, subject, text, stat] = p[..] else { return bad("unexpected git log output") };
    let parents: Vec<String> = parents.split_whitespace().map(String::from).collect();
    if merge && parents.len() < 2 {
        return Ok(String::new());
    }
    let mut body = text.trim().to_string();
    let mut title = subject.trim().to_string();
    if title.chars().count() > MAX_TITLE {
        body = format!("{title}\n\n{body}");
        title = title.chars().take(MAX_TITLE - 1).chain(['…']).collect();
    }
    if title.is_empty() {
        title = format!("commit {}", &sha[..12.min(sha.len())]);
    }
    body = format!("{body}\n\n{}", stat.trim());
    let who = ctx::who();
    client::add(
        home,
        AddReq {
            cwd,
            title,
            body,
            kind: Some("commit".into()),
            key: Some(format!("commit:{sha}")),
            parents,
            replaces: amended(&git).map(|old| format!("commit:{old}")),
            ts: time.parse::<i64>().ok().map(|s| s * 1000),
            // Commits made from an editor or git GUI have no terminal and no agent env.
            agent: Some(if who.agent == "unknown" { "user".into() } else { who.agent }),
            model: who.model,
            session: who.session,
            ..Default::default()
        },
    )
}

/// The commit that `git commit --amend` just replaced, from the last reflog line.
fn amended(git: &Path) -> Option<String> {
    let mut f = fs::File::open(git.join("logs/HEAD")).ok()?;
    let len = f.metadata().ok()?.len();
    f.seek(SeekFrom::Start(len.saturating_sub(8192))).ok()?;
    let mut b = vec![];
    f.read_to_end(&mut b).ok()?;
    let text = String::from_utf8_lossy(&b);
    let (head, msg) = text.trim_end().lines().last()?.split_once('\t')?;
    msg.starts_with("commit (amend)").then(|| head.split(' ').next().map(String::from))?
}
