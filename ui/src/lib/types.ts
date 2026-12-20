export type Kind = 'note' | 'milestone' | 'decision' | 'bug' | 'fix' | 'commit' | 'release';

export interface Asset {
  hash: string;
  mime: string;
  w: number | null;
  h: number | null;
  ms: number | null;
  blur: string | null;
  /** 0 = previews pending, 1 = ready, 2 = failed */
  state: number;
  meta: { sprite?: { n: number; cols: number; tw: number; th: number } } | null;
  caption?: string;
  error?: string | null;
}

export interface Item {
  seq: number;
  id: string;
  ts: number;
  kind: Kind;
  title: string;
  text: string;
  agent: string;
  commit: string | null;
  tags: string[];
  /** number of media files */
  n: number;
  m: Asset | null;
}

export interface Link {
  target: string;
  title: string | null;
  kind: Kind | null;
}

export interface Entry {
  seq: number;
  id: string;
  ts: number;
  kind: Kind;
  title: string;
  body: string;
  agent: string;
  model: string | null;
  session: string | null;
  branch: string | null;
  commit: string | null;
  subject: string | null;
  versions: number;
  tags: string[];
  media: Asset[];
  links: Link[];
  backlinks: Link[];
}

/** One slot per entry, newest first. `t`: i/v/a/n media type, `k`: first letter of the kind. */
export interface Index {
  days: [string, number][];
  s: number[];
  r: number[];
  t: string;
  k: string;
  /** Branch view only. Lane of each entry. */
  l?: number[];
  lanes?: { name: string; c: number; fork: number | null }[];
  merges?: [number, number][];
  /** Lane of the main branch; null with agents as lanes. */
  trunk?: number | null;
}

/** A tag, with everything below it. */
export interface Node {
  t: string;
  n: number;
  last: number;
  /** newest entry */
  e: number;
  bugs: number;
  spark: number[];
  /** newest entries with a picture */
  s: number[];
}

export interface Tree {
  from: number;
  to: number;
  nodes: Node[];
}

export type ViewName = 'timeline' | 'tree' | 'branches' | 'activity';
export type By = 'branch' | 'agent';

export interface Project {
  id: string;
  name: string;
  entries: number;
  last: number;
  cover: Asset | null;
}

export const FILTERS = ['kind', 'agent', 'tag', 'branch', 'subject', 'media', 'since'] as const;
export type FilterKey = (typeof FILTERS)[number];
export type Filters = Partial<Record<FilterKey, string>>;
export type Facets = Record<'kind' | 'agent' | 'tag' | 'branch' | 'subject', [string, number][]>;
