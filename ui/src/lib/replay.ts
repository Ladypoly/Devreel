import { app, original, thumb, thumbFor } from './app.svelte';
import { agentColor, blur, dateOf, dayTitle, span } from './format';
import type { Index, Item } from './types';

/**
 * The project as a film: pictures and milestones, oldest first. One function draws a moment of it,
 * on the screen and into the video file, so both look the same.
 */
export interface Frame {
  /** Missing on the opening title. */
  item?: Item;
  title: string;
  ms: number;
  start: number;
  /** Place on the time axis, 0 to 1. */
  x: number;
  date: string;
  pic?: HTMLImageElement;
  haze?: HTMLImageElement;
  clip?: HTMLVideoElement;
  /** Second the clip starts at. */
  from?: number;
  ready?: Promise<void>;
  done?: boolean;
}

export interface Film {
  frames: Frame[];
  total: number;
  bars: number[];
  flags: { x: number; release: boolean }[];
}

const MAX = 120;
const LENGTH = 75_000;
export const FADE = 420;
const BARS = 180;
const CLIP = 3000;

/** Entries worth showing. Of a long project: one per stretch, releases and milestones first. */
function choose(ix: Index): number[] {
  const all: number[] = [];
  for (let i = ix.s.length - 1; i >= 0; i--) if ('iv'.includes(ix.t[i]) || 'mr'.includes(ix.k[i])) all.push(i);
  if (all.length <= MAX) return all;
  const rank = (i: number) => (ix.k[i] === 'r' ? 4 : ix.k[i] === 'm' ? 2 : 0) + ('iv'.includes(ix.t[i]) ? 1 : 0);
  return Array.from({ length: MAX }, (_, b) => {
    const part = all.slice(Math.floor((b * all.length) / MAX), Math.floor(((b + 1) * all.length) / MAX));
    return part.reduce((best, i) => (rank(i) > rank(best) ? i : best));
  });
}

/** Days since the epoch, plus the place within the day: the index knows no exact times. */
function times(ix: Index) {
  const t = new Float64Array(ix.s.length);
  const day: string[] = new Array(ix.s.length);
  let i = 0;
  for (const [date, n] of ix.days) {
    const d = Math.round(dateOf(date).getTime() / 86_400_000);
    for (let k = 0; k < n; k++, i++) {
      t[i] = d + (n - k - 0.5) / n;
      day[i] = date;
    }
  }
  return { t, day };
}

export async function film(ix: Index, name: string): Promise<Film> {
  const picks = choose(ix);
  for (let i = 0; i < picks.length; i += 400) await app.want(picks.slice(i, i + 400).map((p) => ix.s[p]));
  const { t, day } = times(ix);
  const n = ix.s.length;
  const t0 = Math.floor(t[n - 1]);
  const width = Math.max(1, Math.ceil(t[0]) - t0);
  const x = (i: number) => (t[i] - t0) / width;

  const bars = new Array<number>(BARS).fill(0);
  for (let i = 0; i < n; i++) bars[Math.min(BARS - 1, Math.floor(x(i) * BARS))]++;
  const top = Math.max(...bars);
  // At most one dot per place; a release hides milestones beside it.
  const dots = new Map<number, { x: number; release: boolean }>();
  for (let i = 0; i < n; i++) {
    if (!'mr'.includes(ix.k[i])) continue;
    const at = Math.round(x(i) * BARS);
    if (!dots.has(at) || ix.k[i] === 'r') dots.set(at, { x: x(i), release: ix.k[i] === 'r' });
  }
  const flags = [...dots.values()];

  const each = Math.min(1900, Math.max(620, LENGTH / Math.max(1, picks.length)));
  const frames: Frame[] = [{ title: name, ms: 2200, start: 0, x: 0, date: span(dateOf(day[n - 1]).getTime(), dateOf(day[0]).getTime()) }];
  for (const i of picks) {
    const item = app.items.get(ix.s[i]);
    if (item) frames.push({ item, title: item.title, ms: length(item, each), start: 0, x: x(i), date: dayTitle(day[i]) });
  }
  return { frames, total: lay(frames), bars: bars.map((b) => (b ? Math.max(0.08, b / top) : 0)), flags };
}

function length(item: Item, each: number) {
  if (item.kind === 'milestone' || item.kind === 'release') return Math.max(each * 1.6, 1500);
  return item.m?.mime.startsWith('video/') ? Math.max(each * 1.4, 1200) : each;
}

function lay(frames: Frame[]) {
  let t = 0;
  for (const f of frames) {
    f.start = t;
    t += f.ms;
  }
  return t;
}

/** A new entry while the film is open. */
export function append(f: Film, item: Item) {
  if (!item.m?.blur && item.kind !== 'milestone' && item.kind !== 'release') return;
  f.frames.push({ item, title: item.title, ms: 2600, start: 0, x: 1, date: 'Just now' });
  f.total = lay(f.frames);
}

export function frameAt(f: Film, t: number): number {
  let i = f.frames.length - 1;
  while (i > 0 && f.frames[i].start > t) i--;
  return i;
}

// ---- pictures

const image = (src: string) => {
  const i = new Image();
  i.src = src;
  return i.decode().then(
    () => i,
    () => undefined,
  );
};

export function load(f: Frame): Promise<void> {
  return (f.ready ??= fetchAll(f).finally(() => (f.done = true)));
}

async function fetchAll(f: Frame) {
  const m = f.item?.m;
  if (!m || m.mime.startsWith('audio/')) return;
  const haze = blur(m).slice(4, -1);
  const svg = m.mime === 'image/svg+xml';
  [f.haze, f.pic] = await Promise.all([haze ? image(haze) : undefined, image(svg ? `/media/${app.project}/${m.hash}` : thumbFor(m, 1600))]);
  if (!m.mime.startsWith('video/')) return;
  // Like the previews: past the first second, which is often black.
  f.from = (m.ms ?? 0) > 4000 ? 1 : 0;
  f.clip = await video(original(m.hash), f.from);
  if (f.clip) return;
  f.from = 0;
  f.clip = await video(thumb(m.hash, 'hover.mp4'), 0); // format this browser cannot play
}

function video(src: string, from: number): Promise<HTMLVideoElement | undefined> {
  const v = document.createElement('video');
  v.muted = v.loop = v.playsInline = true;
  v.preload = 'auto';
  v.src = src;
  return new Promise((r) => {
    v.onerror = () => r(undefined);
    v.onloadeddata = () => {
      if (!v.videoWidth) return r(undefined);
      if (!from) return r(v);
      v.onseeked = () => r(v);
      v.currentTime = from;
    };
  });
}

/** Decoded pictures are big: only those around the playhead stay. */
export function keep(film: Film, at: number) {
  film.frames.forEach((f, i) => {
    if (i >= at - 1 && i <= at + 4) load(f);
    else if (f.ready) {
      f.clip?.removeAttribute('src');
      f.ready = f.pic = f.haze = f.clip = f.done = undefined;
    }
  });
}

// ---- drawing

const FONT = "'Instrument Sans Variable', system-ui, sans-serif";
const KIND: Record<string, string> = { milestone: '#ffb545', release: '#c79bff' };

function fit(c: CanvasRenderingContext2D, s: string, w: number): string {
  if (c.measureText(s).width <= w) return s;
  let n = s.length;
  while (n > 1 && c.measureText(s.slice(0, n) + '…').width > w) n--;
  return s.slice(0, n).trimEnd() + '…';
}

function wrap(c: CanvasRenderingContext2D, s: string, w: number, max: number): string[] {
  const out: string[] = [];
  let line = '';
  for (const word of s.split(' ')) {
    const next = line ? `${line} ${word}` : word;
    if (line && c.measureText(next).width > w) {
      out.push(line);
      line = word;
    } else line = next;
  }
  out.push(line);
  if (out.length > max) out.splice(max - 1, out.length, out.slice(max - 1).join(' '));
  return out.map((l) => fit(c, l, w));
}

/** `k` = size of text and margins; 1 in a 1080 px high picture. */
export function draw(c: CanvasRenderingContext2D, W: number, H: number, k: number, f: Film, t: number, calm: boolean) {
  const at = frameAt(f, t);
  const now = f.frames[at];
  const p = t - now.start;
  const mix = at === 0 || calm ? 1 : Math.min(1, p / FADE);
  const a = 1 - (1 - mix) ** 3;

  c.globalAlpha = 1;
  c.fillStyle = '#0b0e0f';
  c.fillRect(0, 0, W, H);
  c.imageSmoothingQuality = 'high';
  if (a < 1) scene(c, W, H, k, f.frames[at - 1], f.frames[at - 1].ms + p, 1 - a, calm);
  scene(c, W, H, k, now, p, a, calm);
  c.globalAlpha = 1;
  track(c, W, H, k, f, place(f, t));
}

/** Between two frames the playhead glides. */
export function place(f: Film, t: number): number {
  const i = frameAt(f, t);
  const now = f.frames[i];
  const next = f.frames[i + 1] ?? now;
  return now.x + (next.x - now.x) * Math.min(1, (t - now.start) / now.ms);
}

function scene(c: CanvasRenderingContext2D, W: number, H: number, k: number, f: Frame, p: number, alpha: number, calm: boolean) {
  const side = Math.min(70 * k, W * 0.05);
  const foot = 232 * k;
  const color = f.item ? KIND[f.item.kind] : undefined;
  const src = f.clip ?? f.pic;
  c.textBaseline = 'alphabetic';

  if (f.haze) {
    const s = Math.max(W / f.haze.width, H / f.haze.height) * 1.1;
    c.globalAlpha = alpha * 0.34;
    c.drawImage(f.haze, (W - f.haze.width * s) / 2, (H - f.haze.height * s) / 2, f.haze.width * s, f.haze.height * s);
  }
  c.globalAlpha = alpha;

  if (!src) {
    // Words alone: the opening, and milestones without a picture.
    const size = (f.item ? 92 : 150) * k;
    c.textAlign = 'left';
    c.font = `680 ${size}px ${FONT}`;
    c.letterSpacing = `${-0.035 * size}px`;
    const lines = wrap(c, f.title, Math.min(W - 2 * side, 1500 * k), 3);
    let y = (H - foot) / 2 - ((lines.length - 1) * size * 1.04) / 2 + size * 0.3;
    c.fillStyle = '#edf1f1';
    for (const l of lines) {
      c.fillText(l, side, y);
      y += size * 1.04;
    }
    c.letterSpacing = '0px';
    c.font = `500 ${34 * k}px ${FONT}`;
    c.fillStyle = color ?? '#a3aeb0';
    c.fillText(f.item ? f.item.kind[0].toUpperCase() + f.item.kind.slice(1) : f.date, side, y - size * 1.04 + 62 * k);
  } else {
    const sw = src instanceof HTMLVideoElement ? src.videoWidth : src.naturalWidth;
    const sh = src instanceof HTMLVideoElement ? src.videoHeight : src.naturalHeight;
    const top = 64 * k;
    const bw = W - 2 * side;
    const bh = H - foot - top;
    // A thumbnail-sized picture may grow a little, not into mush.
    const s = Math.min(bw / sw, bh / sh, (f.item!.m!.w ?? sw) < 600 ? 3 : 99);
    const w = sw * s;
    const h = sh * s;
    const x = (W - w) / 2;
    const y = top + (bh - h) / 2;
    const z = calm || f.clip ? 1 : 1 + 0.022 * Math.min(1, p / f.ms);
    c.save();
    c.beginPath();
    c.roundRect(x, y, w, h, 12 * k);
    c.clip();
    c.drawImage(src, x - (w * (z - 1)) / 2, y - (h * (z - 1)) / 2, w * z, h * z);
    c.restore();
  }
  if (!f.item) return;

  const wide = W > 1000 * k;
  const y = H - foot + 72 * k;
  c.textAlign = 'right';
  c.font = `500 ${32 * k}px ${FONT}`;
  c.fillStyle = '#a3aeb0';
  const when = c.measureText(f.date).width;
  c.fillText(f.date, W - side, wide ? y : y + 46 * k);
  c.textAlign = 'left';
  if (src) {
    c.font = `640 ${42 * k}px ${FONT}`;
    c.letterSpacing = `${-0.6 * k}px`;
    c.fillStyle = '#edf1f1';
    c.fillText(fit(c, f.title, W - 2 * side - (wide ? when + 50 * k : 0)), side, y);
    c.letterSpacing = '0px';
  }
  c.beginPath();
  c.arc(side + 8 * k, y + 37 * k, 8 * k, 0, 7);
  c.fillStyle = agentColor(f.item.agent);
  c.fill();
  c.font = `500 ${28 * k}px ${FONT}`;
  c.fillStyle = '#a3aeb0';
  c.fillText(f.item.agent, side + 28 * k, y + 46 * k);
  if (color && src) {
    const after = side + 28 * k + c.measureText(f.item.agent).width + 26 * k;
    c.fillStyle = color;
    c.fillText(f.item.kind[0].toUpperCase() + f.item.kind.slice(1), after, y + 46 * k);
  }
}

function track(c: CanvasRenderingContext2D, W: number, H: number, k: number, f: Film, x: number) {
  const side = Math.min(70 * k, W * 0.05);
  const w = W - 2 * side;
  const base = H - 40 * k;
  const step = w / f.bars.length;
  f.bars.forEach((b, i) => {
    c.fillStyle = (i + 0.5) / f.bars.length <= x ? '#edf1f1b0' : '#edf1f138';
    if (b) c.fillRect(side + i * step, base - b * 40 * k, Math.max(1, step - Math.max(1, 2 * k)), b * 40 * k);
  });
  c.fillStyle = '#edf1f12e';
  c.fillRect(side, base + 3 * k, w, Math.max(1, 2 * k));
  for (const m of f.flags) {
    c.beginPath();
    c.arc(side + m.x * w, base + 16 * k, 4.5 * k, 0, 7);
    c.fillStyle = m.release ? KIND.release : KIND.milestone;
    c.globalAlpha = m.x <= x ? 1 : 0.4;
    c.fill();
  }
  c.globalAlpha = 1;
  c.fillStyle = '#ff6a3d';
  c.fillRect(side + x * w - 2 * k, base - 46 * k, 4 * k, 54 * k);
}

// ---- video file

export async function save(film: Film, onprogress: (p: number) => void, stop: AbortSignal): Promise<Blob | null> {
  const FPS = 30;
  const [W, H] = [1920, 1080];
  const { Output, Mp4OutputFormat, BufferTarget, CanvasSource, QUALITY_HIGH, getFirstEncodableVideoCodec } = await import('mediabunny');
  const codec = await getFirstEncodableVideoCodec(['avc', 'hevc', 'av1', 'vp9'], { width: W, height: H, quality: QUALITY_HIGH });
  if (!codec) throw new Error('This browser cannot write videos. Chrome, Edge and Safari can.');
  const canvas = document.createElement('canvas');
  canvas.width = W;
  canvas.height = H;
  const c = canvas.getContext('2d', { alpha: false })!;
  // Own copies: the film on the screen drops pictures as it moves.
  const own: Film = { ...film, frames: film.frames.map(({ item, title, ms, start, x, date }) => ({ item, title, ms, start, x, date })) };
  const out = new Output({ format: new Mp4OutputFormat(), target: new BufferTarget() });
  const video = new CanvasSource(canvas, { codec, quality: QUALITY_HIGH });
  out.addVideoTrack(video, { frameRate: FPS });
  await out.start();
  const count = Math.floor((own.total / 1000) * FPS);
  let shown = -1;
  for (let n = 0; n < count; n++) {
    if (stop.aborted) {
      await out.cancel();
      return null;
    }
    const t = (n * 1000) / FPS;
    const i = frameAt(own, t);
    if (i !== shown) {
      shown = i;
      keep(own, i);
      await load(own.frames[i]);
      onprogress(n / count);
      await new Promise((r) => setTimeout(r)); // lets the page draw and hear "Cancel"
    }
    const { clip, start, from = 0 } = own.frames[i];
    if (clip) await seek(clip, from + ((t - start) % CLIP) / 1000);
    draw(c, W, H, 1, own, t, false);
    await video.add(n / FPS, 1 / FPS);
  }
  await out.finalize();
  return new Blob([out.target.buffer!], { type: 'video/mp4' });
}

function seek(v: HTMLVideoElement, s: number): Promise<void> {
  const to = Math.min(s, Math.max(0, v.duration - 0.05));
  if (Math.abs(v.currentTime - to) < 0.005) return Promise.resolve();
  return new Promise((r) => {
    v.onseeked = v.onerror = () => r();
    v.currentTime = to;
  });
}
