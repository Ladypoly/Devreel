//! Previews, made in the background after `add` has answered.
//! Files per asset in `thumbs/<hh>/`: `-256/-512/-1600.webp`, video `-hover.mp4` and
//! `-sprite.webp`, audio `-peaks.json`.

use crate::{ctx, random_hex};
use fast_image_resize::Resizer;
use image::{DynamicImage, ImageDecoder, ImageReader, metadata::Orientation};
use std::{
    fs,
    io::{ErrorKind, Read},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

pub const TIERS: [u32; 3] = [256, 512, 1600];
const PEAKS: usize = 800;
const FFMPEG_LIMIT: Duration = Duration::from_secs(600);

pub struct Job {
    pub src: PathBuf,
    pub thumbs: PathBuf,
    pub tmp: PathBuf,
    pub hash: String,
    pub mime: String,
}

#[derive(Debug, Default)]
pub struct Derived {
    pub mime: Option<String>,
    pub w: Option<u32>,
    pub h: Option<u32>,
    pub duration_ms: Option<i64>,
    pub thumbhash: Option<Vec<u8>>,
    /// JSON: {"sprite":{"n","cols","tw","th"}}
    pub meta: Option<String>,
}

#[derive(Debug)]
pub enum Fail {
    /// Not this file's fault: leave it pending.
    NoFfmpeg,
    Broken(String),
}

impl<E: std::fmt::Display> From<E> for Fail {
    fn from(e: E) -> Self {
        Fail::Broken(e.to_string())
    }
}

type Res<T> = Result<T, Fail>;

pub fn thumb_path(thumbs: &Path, hash: &str, suffix: &str) -> PathBuf {
    thumbs.join(&hash[..2]).join(format!("{hash}-{suffix}"))
}

pub fn run(j: &Job) -> Res<Derived> {
    fs::create_dir_all(thumb_path(&j.thumbs, &j.hash, "").parent().unwrap())?;
    fs::create_dir_all(&j.tmp)?;
    match j.mime.split('/').next() {
        Some("image") if j.mime == "image/svg+xml" => {
            let (w, h) = svg_size(&String::from_utf8_lossy(&fs::read(&j.src)?)).unzip();
            Ok(Derived { w, h, ..Default::default() })
        }
        Some("image") => {
            // HEIC, JPEG XL and other formats the image crate cannot read go through ffmpeg.
            let img = decode(&j.src).or_else(|e| match frame(j, 0.0) {
                Err(Fail::NoFfmpeg) => Err(Fail::NoFfmpeg),
                other => other.map_err(|_| e),
            })?;
            thumbs(j, img)
        }
        Some("video") => video(j),
        _ => audio(j, probe(j)?.duration),
    }
}

fn decode(p: &Path) -> Res<DynamicImage> {
    let mut dec = ImageReader::open(p)?.with_guessed_format()?.into_decoder()?;
    let turn = dec.orientation().unwrap_or(Orientation::NoTransforms);
    let mut img = DynamicImage::from_decoder(dec)?;
    img.apply_orientation(turn);
    Ok(img)
}

fn thumbs(j: &Job, img: DynamicImage) -> Res<Derived> {
    let (w, h) = (img.width(), img.height());
    let mut cur = DynamicImage::ImageRgba8(img.into_rgba8());
    for (i, &tier) in TIERS.iter().enumerate().rev() {
        // A 300 px image gets 256 and 512 (at its own size), but no 1600.
        if i > 0 && w.max(h) <= TIERS[i - 1] {
            continue;
        }
        cur = fit(cur, tier)?;
        save_webp(j, &cur, &format!("{tier}.webp"))?;
    }
    let tiny = fit(cur, 100)?;
    let hash = thumbhash::rgba_to_thumb_hash(tiny.width() as usize, tiny.height() as usize, tiny.as_bytes());
    Ok(Derived { w: Some(w), h: Some(h), thumbhash: Some(hash), ..Default::default() })
}

/// Shrinks so the long side is at most `max`; never enlarges.
fn fit(img: DynamicImage, max: u32) -> Res<DynamicImage> {
    let long = img.width().max(img.height());
    if long <= max {
        return Ok(img);
    }
    let scale = |v: u32| ((v as f64 * max as f64 / long as f64).round() as u32).max(1);
    let mut out = DynamicImage::new_rgba8(scale(img.width()), scale(img.height()));
    Resizer::new().resize(&img, &mut out, None)?;
    Ok(out)
}

fn save_webp(j: &Job, img: &DynamicImage, suffix: &str) -> Res<()> {
    let data = webp::Encoder::from_rgba(img.as_bytes(), img.width(), img.height())
        .encode_simple(false, 80.0)
        .map_err(|e| Fail::Broken(format!("webp: {e:?}")))?;
    publish(j, suffix, |tmp| Ok(fs::write(tmp, &*data)?))
}

/// Readers never see half a file.
fn publish(j: &Job, suffix: &str, write: impl FnOnce(&Path) -> Res<()>) -> Res<()> {
    let ext = suffix.rsplit('.').next().unwrap();
    let tmp = j.tmp.join(format!("{}.{ext}", random_hex()));
    let done = write(&tmp).and_then(|_| Ok(fs::rename(&tmp, thumb_path(&j.thumbs, &j.hash, suffix))?));
    if done.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    done
}

struct Probe {
    duration: f64,
    has_video: bool,
}

fn probe(j: &Job) -> Res<Probe> {
    let mut c = tool("ffprobe");
    c.args(["-v", "error", "-of", "json", "-show_entries"])
        .arg("format=duration:stream=codec_type:stream_disposition=attached_pic")
        .arg(&j.src);
    let out = c.stdin(Stdio::null()).output().map_err(spawn_err)?;
    if !out.status.success() {
        return Err(Fail::Broken(last_line(&out.stderr)));
    }
    let v: serde_json::Value = serde_json::from_slice(&out.stdout)?;
    let has_video = v["streams"].as_array().is_some_and(|s| {
        // Cover art in a music file is a "video" stream too.
        s.iter().any(|s| s["codec_type"] == "video" && s["disposition"]["attached_pic"] != 1)
    });
    let duration = v["format"]["duration"].as_str().and_then(|d| d.parse().ok()).unwrap_or(0.0);
    Ok(Probe { duration, has_video })
}

fn video(j: &Job) -> Res<Derived> {
    let p = probe(j)?;
    if !p.has_video {
        let mut d = audio(j, p.duration)?;
        d.mime = Some(j.mime.replacen("video/", "audio/", 1));
        return Ok(d);
    }
    // First frames are often black.
    let start = if p.duration > 4.0 { 1.0 } else { 0.0 };
    let mut d = thumbs(j, frame(j, start)?)?;
    d.duration_ms = (p.duration > 0.0).then_some((p.duration * 1000.0) as i64);

    // Extras: a video without them is still a good entry.
    let hover = publish(j, "hover.mp4", |tmp| {
        let mut c = tool("ffmpeg");
        c.args(["-nostdin", "-v", "error", "-ss", &start.to_string(), "-t", "3", "-i"]).arg(&j.src);
        c.args(["-an", "-sn", "-dn", "-vf"]).arg(
            "scale='if(gte(iw,ih),min(512,iw),-2)':'if(gte(iw,ih),-2,min(512,ih))',\
             crop='trunc(iw/2)*2':'trunc(ih/2)*2'",
        );
        c.args(["-c:v", "libx264", "-preset", "veryfast", "-crf", "28", "-pix_fmt", "yuv420p"]);
        c.args(["-movflags", "+faststart", "-y"]).arg(tmp);
        wait(c, j)
    });
    if let Err(Fail::Broken(e)) = hover {
        eprintln!("hover preview {}: {e}", j.hash);
    }
    if p.duration >= 1.0 {
        match sprite(j, p.duration) {
            Ok(meta) => d.meta = Some(meta),
            Err(Fail::Broken(e)) => eprintln!("sprite {}: {e}", j.hash),
            Err(Fail::NoFfmpeg) => {}
        }
    }
    Ok(d)
}

/// Grid of evenly spaced frames, for scrubbing on hover.
fn sprite(j: &Job, duration: f64) -> Res<String> {
    let n = (duration.ceil() as u32).clamp(4, 40);
    let (cols, rows) = (8, n.div_ceil(8));
    let mut c = tool("ffmpeg");
    c.args(["-nostdin", "-v", "error"]);
    if duration > 120.0 {
        c.args(["-skip_frame", "nokey"]); // decoding every frame of a long video takes minutes
    }
    c.arg("-i").arg(&j.src).args(["-an", "-sn", "-dn", "-frames:v", "1", "-vf"]);
    c.arg(format!("fps={n}/{duration},scale=160:-2,tile={cols}x{rows}"));
    let img = to_image(c, j)?;
    let (tw, th) = (img.width() / cols, img.height() / rows);
    save_webp(j, &DynamicImage::ImageRgba8(img.into_rgba8()), "sprite.webp")?;
    Ok(serde_json::json!({"sprite": {"n": n, "cols": cols, "tw": tw, "th": th}}).to_string())
}

fn frame(j: &Job, at: f64) -> Res<DynamicImage> {
    let mut c = tool("ffmpeg");
    c.args(["-nostdin", "-v", "error"]);
    if at > 0.0 {
        c.args(["-ss", &at.to_string()]);
    }
    c.arg("-i").arg(&j.src).args(["-an", "-sn", "-dn", "-frames:v", "1"]);
    to_image(c, j)
}

fn to_image(mut c: Command, j: &Job) -> Res<DynamicImage> {
    let tmp = j.tmp.join(format!("{}.png", random_hex()));
    c.args(["-f", "image2", "-c:v", "png", "-y"]).arg(&tmp);
    let img = wait(c, j).and_then(|_| decode(&tmp));
    let _ = fs::remove_file(&tmp);
    img
}

fn audio(j: &Job, duration: f64) -> Res<Derived> {
    const RATE: usize = 8000;
    let mut c = tool("ffmpeg");
    c.args(["-nostdin", "-v", "error", "-i"]).arg(&j.src);
    c.args(["-vn", "-ac", "1", "-ar", &RATE.to_string(), "-f", "s16le", "-"]);
    let mut child = c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(spawn_err)?;
    let mut pcm = std::io::BufReader::with_capacity(1 << 16, child.stdout.take().unwrap());
    // One value per 10 ms, so memory stays small for hours of audio.
    let mut fine: Vec<u8> = vec![];
    let mut block = [0u8; RATE / 100 * 2];
    let mut samples = 0usize;
    loop {
        let mut n = 0;
        while n < block.len() {
            match pcm.read(&mut block[n..])? {
                0 => break,
                k => n += k,
            }
        }
        if n < 2 {
            break;
        }
        samples += n / 2;
        let top = block[..n].as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b).unsigned_abs()).max();
        fine.push((top.unwrap_or(0) >> 7).min(255) as u8);
    }
    let ok = child.wait()?.success();
    if fine.is_empty() || (!ok && samples < RATE) {
        return Err(Fail::Broken("no readable audio".into()));
    }
    let per = fine.len().div_ceil(PEAKS).max(1);
    let peaks: Vec<u8> = fine.chunks(per).map(|c| *c.iter().max().unwrap()).collect();
    publish(j, "peaks.json", |tmp| Ok(fs::write(tmp, serde_json::to_vec(&peaks)?)?))?;
    let secs = if duration > 0.0 { duration } else { samples as f64 / RATE as f64 };
    Ok(Derived { duration_ms: Some((secs * 1000.0) as i64), ..Default::default() })
}

fn svg_size(s: &str) -> Option<(u32, u32)> {
    let tag = &s[s.find("<svg")?..];
    let tag = &tag[..tag.find('>')?];
    let attr = |name: &str| {
        let (_, rest) = tag.split_once(&format!(" {name}="))?;
        let quote = rest.chars().next()?;
        rest[1..].split(quote).next()
    };
    let px = |v: Option<&str>| v?.trim().trim_end_matches("px").parse::<f64>().ok();
    let (w, h) = match (px(attr("width")), px(attr("height"))) {
        (Some(w), Some(h)) => (w, h),
        _ => {
            let b: Vec<f64> =
                attr("viewBox")?.split([' ', ',']).filter_map(|v| v.trim().parse().ok()).collect();
            (*b.get(2)?, *b.get(3)?)
        }
    };
    (w >= 1.0 && h >= 1.0).then_some((w as u32, h as u32))
}

pub fn tool(name: &str) -> Command {
    // DEVREEL_FFMPEG = folder that holds ffmpeg and ffprobe
    let mut c = match std::env::var_os("DEVREEL_FFMPEG") {
        Some(dir) => Command::new(Path::new(&dir).join(name)),
        None => Command::new(name),
    };
    ctx::quiet(&mut c, true);
    c
}

pub fn has_ffmpeg() -> bool {
    ["ffmpeg", "ffprobe"].iter().all(|t| tool(t).arg("-version").output().is_ok_and(|o| o.status.success()))
}

fn spawn_err(e: std::io::Error) -> Fail {
    if e.kind() == ErrorKind::NotFound { Fail::NoFfmpeg } else { e.into() }
}

/// stderr goes to a file: a pipe nobody reads would block ffmpeg on very broken videos.
fn wait(mut c: Command, j: &Job) -> Res<()> {
    let log = j.tmp.join(format!("{}.log", random_hex()));
    let mut child =
        c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(fs::File::create(&log)?).spawn().map_err(spawn_err)?;
    let t = Instant::now();
    let status = loop {
        if let Some(s) = child.try_wait()? {
            break Some(s);
        }
        if t.elapsed() > FFMPEG_LIMIT {
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    let err = last_line(&fs::read(&log).unwrap_or_default());
    let _ = fs::remove_file(&log);
    match status {
        Some(s) if s.success() => Ok(()),
        Some(_) => Err(Fail::Broken(err)),
        None => Err(Fail::Broken("ffmpeg took over 10 minutes".into())),
    }
}

fn last_line(b: &[u8]) -> String {
    String::from_utf8_lossy(b).lines().rfind(|l| !l.trim().is_empty()).unwrap_or("ffmpeg failed").trim().into()
}
