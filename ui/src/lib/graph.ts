import { agentColor } from './format';
import type { Index } from './types';

/** One branch or agent: a vertical line over the entries `top` to `bottom`. */
export interface Lane {
  name: string;
  color: string;
  /** Eight colours; further branches differ by dashes too. */
  dash: string | null;
  col: number;
  n: number;
  newest: number;
  oldest: number;
  /** Reach of the line including its curves; nothing else may use the column there. */
  top: number;
  bottom: number;
  /** Entry of another lane where this one began. */
  fork: number | null;
}

export interface Graph {
  lanes: Lane[];
  /** [entry that merged, newest merged entry] */
  merges: [number, number][];
  cols: number;
}

export const NONE: Graph = { lanes: [], merges: [], cols: 0 };

export function graph(ix: Index): Graph {
  if (!ix.l || !ix.lanes) return NONE;
  const agents = ix.trunk === null;
  const lanes: Lane[] = ix.lanes.map((l, i) => ({
    name: l.name,
    color: i === ix.trunk ? 'var(--trunk)' : agents ? agentColor(l.name) : `var(--lane${l.c % 8})`,
    dash: agents || i === ix.trunk ? null : [null, '9 4', '2 4'][Math.floor(l.c / 8) % 3],
    col: 0,
    n: 0,
    newest: -1,
    oldest: 0,
    top: 0,
    bottom: 0,
    fork: l.fork,
  }));
  ix.l.forEach((l, i) => {
    const a = lanes[l];
    if (a.newest < 0) a.newest = a.top = i;
    a.oldest = a.bottom = i;
    a.n++;
  });
  for (const a of lanes) if (a.fork !== null) a.bottom = Math.max(a.bottom, a.fork);
  const merges = ix.merges ?? [];
  for (const [i, j] of merges) lanes[ix.l[j]].top = Math.min(lanes[ix.l[j]].top, i);

  if (agents) {
    [...lanes].sort((a, b) => b.n - a.n).forEach((a, col) => (a.col = col));
    return { lanes, merges: [], cols: lanes.length };
  }
  // The trunk keeps the first column; others take the first one that is free again.
  const ends: number[] = [Infinity];
  for (const a of lanes.filter((_, i) => i !== ix.trunk).sort((a, b) => a.top - b.top)) {
    let col = ends.findIndex((e) => e < a.top);
    if (col < 0) col = ends.length;
    ends[col] = a.bottom;
    a.col = col;
  }
  return { lanes, merges, cols: ends.length };
}
