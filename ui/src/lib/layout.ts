import type { Index } from './types';

/**
 * Places every entry before anything is loaded: shapes come with the index. So the scrollbar is
 * exact, nothing shifts, and 100k entries take a few milliseconds.
 */
export interface Layout {
  x: Float32Array;
  y: Float64Array;
  w: Float32Array;
  h: Float32Array;
  rows: { y: number; h: number; from: number; to: number }[];
  days: { date: string; count: number; from: number; x: number; y: number; w: number }[];
  height: number;
}

export const GAP = 6;
export const HEAD = 46;
const DAY_GAP_X = 28;
const DAY_GAP_Y = 22;
const MIN_DAY = 132;

/** Width divided by height. */
export function shape(ix: Index, i: number, rowH: number): number {
  const t = ix.t[i];
  if (t === 'i' || t === 'v') return Math.min(3.2, Math.max(0.45, (ix.r[i] || 178) / 100));
  // Cards hold text, so they need a width in pixels rather than a proportion.
  const px = t === 'a' ? 1.7 * rowH : 1.35 * rowH;
  return Math.min(340, Math.max(180, px)) / rowH;
}

/** Commits are short and come in bursts, so neighbours share one column. */
const isCommit = (ix: Index, i: number) => ix.k[i] === 'c' && ix.t[i] === 'n';
const COMMIT = 56; // lowest useful height of one

export function layout(ix: Index, width: number, rowH: number): Layout {
  const n = ix.s.length;
  const L: Layout = {
    x: new Float32Array(n),
    y: new Float64Array(n),
    w: new Float32Array(n),
    h: new Float32Array(n),
    rows: [],
    days: [],
    height: 0,
  };

  // A cell is one entry, or a column of commits. Cell c holds entries first[c] up to first[c + 1].
  const first = new Int32Array(n + 1);
  const ratio = new Float32Array(n);
  const stack = Math.max(1, Math.min(4, Math.floor((rowH + GAP) / (COMMIT + GAP))));
  const cells = (from: number, to: number) => {
    let c = 0;
    for (let i = from; i < to; ) {
      let run = i;
      while (run < to && isCommit(ix, run)) run++;
      if (run === i) {
        ratio[c] = shape(ix, i, rowH);
        first[c++] = i++;
        continue;
      }
      // Even columns: five commits make 3 + 2, not 4 + 1.
      for (let left = Math.ceil((run - i) / stack); left > 0; left--) {
        ratio[c] = Math.min(290, Math.max(176, 1.15 * rowH)) / rowH;
        first[c++] = i;
        i += Math.ceil((run - i) / left);
      }
    }
    first[c] = to;
    return c;
  };

  const place = (from: number, to: number, x: number, y: number, h: number) => {
    for (let c = from; c < to; c++) {
      const w = ratio[c] * h;
      const many = first[c + 1] - first[c];
      const each = (h - (many - 1) * GAP) / many;
      for (let k = 0; k < many; k++) {
        const i = first[c] + k;
        L.x[i] = x;
        L.y[i] = y + k * (each + GAP);
        L.w[i] = w;
        L.h[i] = each;
      }
      x += w + GAP;
    }
    // Short days share a line, and so a row.
    const last = L.rows[L.rows.length - 1];
    if (last && last.y === y) last.to = first[to];
    else L.rows.push({ y, h, from: first[from], to: first[to] });
  };

  let x = 0; // free space starts here on the current line of short days; 0 = no such line
  let y = 0; // top of the current line
  let at = 0;
  for (const [date, count] of ix.days) {
    const from = at;
    at += count;
    const all = cells(from, at);
    let natural = (all - 1) * GAP;
    for (let c = 0; c < all && natural <= width; c++) natural += ratio[c] * rowH;

    if (natural <= width) {
      const w = Math.min(width, Math.max(natural, MIN_DAY));
      if (x > 0 && x + DAY_GAP_X + w > width) {
        y += HEAD + rowH + DAY_GAP_Y;
        x = 0;
      }
      const left = x > 0 ? x + DAY_GAP_X : 0;
      L.days.push({ date, count, from, x: left, y, w });
      place(0, all, left, y + HEAD, rowH);
      x = left + w;
      continue;
    }

    if (x > 0) {
      y += HEAD + rowH + DAY_GAP_Y;
      x = 0;
    }
    L.days.push({ date, count, from, x: 0, y, w: width });
    let top = y + HEAD;
    let start = 0;
    let sum = 0;
    for (let i = 0; i < all; i++) {
      const before = sum;
      sum += ratio[i];
      const fit = (width - (i - start) * GAP) / sum;
      if (fit > rowH) continue;
      // Break before or after this cell, whichever keeps the row nearer the wanted height.
      const without = i > start ? (width - (i - start - 1) * GAP) / before : Infinity;
      const keep = without - rowH > rowH - fit;
      const end = keep ? i + 1 : i;
      const h = keep ? fit : without;
      place(start, end, 0, top, h);
      top += h + GAP;
      start = end;
      sum = keep ? 0 : ratio[i];
    }
    if (start < all) {
      const full = (width - (all - start - 1) * GAP) / sum;
      const h = full < rowH * 1.25 ? full : rowH;
      place(start, all, 0, top, h);
      top += h + GAP;
    }
    y = top - GAP + DAY_GAP_Y;
  }
  L.height = x > 0 ? y + HEAD + rowH : Math.max(0, y - DAY_GAP_Y);
  return L;
}

const ROW = [44, 58, 76, 104, 140];

/** One entry per line, for the branch view. Commits need less room. */
export function list(ix: Index, width: number, size: number): Layout {
  const n = ix.s.length;
  const L: Layout = {
    x: new Float32Array(n),
    y: new Float64Array(n),
    w: new Float32Array(n).fill(width),
    h: new Float32Array(n),
    rows: new Array(n),
    days: [],
    height: 0,
  };
  const commit = Math.min(36, ROW[size]);
  let y = 0;
  let i = 0;
  for (const [date, count] of ix.days) {
    L.days.push({ date, count, from: i, x: 0, y, w: width });
    y += HEAD;
    for (const end = i + count; i < end; i++) {
      const h = isCommit(ix, i) ? commit : ROW[size];
      L.y[i] = y;
      L.h[i] = h;
      L.rows[i] = { y, h, from: i, to: i + 1 };
      y += h;
    }
    y += 10;
  }
  L.height = y;
  return L;
}

/** First position whose `y` + `h` lies below `top`. Works for rows and days: both go down. */
export function firstBelow<T extends { y: number }>(list: T[], bottom: (t: T) => number, top: number): number {
  let lo = 0;
  let hi = list.length;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (bottom(list[mid]) <= top) lo = mid + 1;
    else hi = mid;
  }
  return lo;
}

/** The day at a scroll position. */
export function dayAt(L: Layout, top: number): number {
  return Math.max(0, firstBelow(L.days, (d) => d.y, top + 1) - 1);
}
