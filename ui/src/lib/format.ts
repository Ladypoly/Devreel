import { thumbHashToDataURL } from 'thumbhash';
import type { Asset, Kind } from './types';

const DAY = 86_400_000;

/** "2026-12-20" as a local date; `new Date(string)` would read it as UTC. */
export function dateOf(s: string): Date {
  const [y, m, d] = s.split('-').map(Number);
  return new Date(y, m - 1, d);
}

const fmt = (o: Intl.DateTimeFormatOptions) => new Intl.DateTimeFormat('en', o);
const weekday = fmt({ weekday: 'long' });
const short = fmt({ weekday: 'short', month: 'short', day: 'numeric' });
const long = fmt({ month: 'short', day: 'numeric', year: 'numeric' });
const clock = new Intl.DateTimeFormat(undefined, { hour: '2-digit', minute: '2-digit' });
const stamp = fmt({ weekday: 'short', month: 'short', day: 'numeric', year: 'numeric' });
export const dayTitle = (date: string) => stamp.format(dateOf(date));
export const dayShort = (ts: number) => (new Date(ts).getFullYear() === new Date().getFullYear() ? short : long).format(ts);
export const monthName = fmt({ month: 'short' });

export function dayLabel(s: string): string {
  const d = dateOf(s);
  const now = new Date();
  const today = new Date(now.getFullYear(), now.getMonth(), now.getDate());
  const ago = Math.round((today.getTime() - d.getTime()) / DAY);
  if (ago === 0) return 'Today';
  if (ago === 1) return 'Yesterday';
  if (ago > 1 && ago < 7) return weekday.format(d);
  return d.getFullYear() === now.getFullYear() ? short.format(d) : long.format(d);
}

export const time = (ts: number) => clock.format(ts);
export const full = (ts: number) => `${stamp.format(ts)}, ${clock.format(ts)}`;

/** "Mar 3 – Apr 5, 2026" */
export const span = (from: number, to: number) => long.formatRange(from, to);

/** Cards show plain text, so light Markdown marks go. */
export const plain = (s: string) => s.replace(/^[ \t]*[>#]+[ \t]*/gm, '').replace(/\*\*|`/g, '').replace(/\n{2,}/g, '\n');

export function ago(ts: number): string {
  const s = (Date.now() - ts) / 1000;
  if (s < 90) return 'just now';
  if (s < 5400) return `${Math.round(s / 60)} min ago`;
  if (s < 129_600) return `${Math.round(s / 3600)} h ago`;
  return `${Math.round(s / 86_400)} days ago`;
}

export function duration(ms: number): string {
  const s = Math.round(ms / 1000);
  const p = (n: number) => String(n).padStart(2, '0');
  return s >= 3600 ? `${Math.floor(s / 3600)}:${p(Math.floor(s / 60) % 60)}:${p(s % 60)}` : `${Math.floor(s / 60)}:${p(s % 60)}`;
}

const AGENTS: Record<string, string> = {
  claude: 'oklch(0.7 0.13 45)',
  codex: 'oklch(0.74 0.1 175)',
  gemini: 'oklch(0.7 0.13 265)',
  cursor: 'oklch(0.78 0.02 250)',
  qwen: 'oklch(0.7 0.14 325)',
  user: 'oklch(0.82 0.09 95)',
};

export function agentColor(name: string): string {
  if (AGENTS[name]) return AGENTS[name];
  let h = 0;
  for (const c of name) h = (h * 31 + c.charCodeAt(0)) % 360;
  return `oklch(0.72 0.12 ${h})`;
}

/** 24 x 24 stroke icons. */
export const KIND_ICON: Record<Kind, string> = {
  milestone: 'M6 21V4h12l-3 4.5L18 13H6',
  release: 'M12 3l8 4.5v9L12 21l-8-4.5v-9L12 3zM4 7.5l8 4.5 8-4.5M12 12v9',
  decision: 'M12 21v-7M12 14L5 7M12 14l7-7M5 12V7h5M19 12V7h-5',
  bug: 'M8 9a4 4 0 018 0v6a4 4 0 01-8 0V9zM9 6L7 3.5M15 6l2-2.5M8 11H3.5M8 15l-4 2.5M16 11h4.5M16 15l4 2.5',
  fix: 'M4.5 12.5l5 5L19.5 7',
  commit: 'M12 8.5a3.5 3.5 0 100 7 3.5 3.5 0 000-7zM2.5 12h6M15.5 12h6',
  note: 'M5 7h14M5 12h14M5 17h8',
};

const blurs = new Map<string, string>();

/** Blurry stand-in, a few hundred bytes, drawn until the real image is there. */
export function blur(m: Asset): string {
  if (!m.blur) return '';
  let url = blurs.get(m.hash);
  if (!url) {
    url = thumbHashToDataURL(Uint8Array.from(atob(m.blur), (c) => c.charCodeAt(0)));
    blurs.set(m.hash, url);
  }
  return `url(${url})`;
}
