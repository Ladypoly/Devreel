use crate::{Result, bad, random_hex};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
};

#[derive(Debug, Clone)]
pub struct Asset {
    pub hash: String,
    pub ext: String,
    pub mime: String,
    pub bytes: u64,
    pub w: Option<u32>,
    pub h: Option<u32>,
}

pub fn file_path(media_dir: &Path, hash: &str, ext: &str) -> PathBuf {
    media_dir.join(&hash[..2]).join(format!("{hash}.{ext}"))
}

/// Type comes from content, not file name: a renamed key file must not get in.
fn sniff(head: &[u8], path: &Path) -> Option<(String, String)> {
    // Before infer: it calls an svg with an <?xml line plain XML.
    let is_svg = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("svg"))
        && String::from_utf8_lossy(head).contains("<svg");
    if is_svg {
        return Some(("image/svg+xml".into(), "svg".into()));
    }
    infer::get(head).and_then(|t| {
        let top = t.mime_type().split('/').next().unwrap_or("");
        ["image", "video", "audio"]
            .contains(&top)
            .then(|| (t.mime_type().to_string(), t.extension().to_string()))
    })
}

/// Copies before returning: agents overwrite `shot.png` on the next run.
pub fn ingest(media_dir: &Path, tmp_dir: &Path, src: &Path) -> Result<Asset> {
    if src.to_str().is_some_and(crate::capture::is_spec) {
        return bad("shot: and rec: work in the command line and in `devreel mcp`, not over HTTP");
    }
    if !src.is_absolute() {
        return bad(format!("media path must be absolute: {}", src.display()));
    }
    let mut f = match File::open(src) {
        Ok(f) if f.metadata()?.is_file() => f,
        _ => return bad(format!("media not found: {}", src.display())),
    };
    let mut buf = vec![0u8; 1 << 20];
    let mut n = read_full(&mut f, &mut buf)?;
    let Some((mime, ext)) = sniff(&buf[..n.min(8192)], src) else {
        return bad(format!("not an image, video or audio file: {}", src.display()));
    };

    fs::create_dir_all(tmp_dir)?;
    let tmp = tmp_dir.join(format!("{}.tmp", random_hex()));
    let copied = (|| -> std::io::Result<(String, u64)> {
        let mut out = File::create(&tmp)?;
        let mut hasher = blake3::Hasher::new();
        let mut bytes = 0u64;
        while n > 0 {
            hasher.update(&buf[..n]);
            out.write_all(&buf[..n])?;
            bytes += n as u64;
            n = read_full(&mut f, &mut buf)?;
        }
        Ok((hasher.finalize().to_hex()[..32].to_string(), bytes))
    })();
    let (hash, bytes) = match copied {
        Ok(v) => v,
        Err(e) => {
            let _ = fs::remove_file(&tmp);
            return Err(e.into());
        }
    };

    let dest = file_path(media_dir, &hash, &ext);
    if dest.exists() {
        fs::remove_file(&tmp)?;
    } else {
        fs::create_dir_all(dest.parent().unwrap())?;
        fs::rename(&tmp, &dest)?;
    }
    let size = mime.starts_with("image/").then(|| imagesize::size(&dest).ok()).flatten();
    Ok(Asset { hash, ext, mime, bytes, w: size.map(|s| s.width as u32), h: size.map(|s| s.height as u32) })
}

fn read_full(f: &mut File, buf: &mut [u8]) -> std::io::Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        match f.read(&mut buf[n..])? {
            0 => break,
            k => n += k,
        }
    }
    Ok(n)
}
