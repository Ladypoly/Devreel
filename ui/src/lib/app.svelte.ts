import { tick } from 'svelte';
import { SvelteMap } from 'svelte/reactivity';
import { HEAD } from './layout';
import { FILTERS, type Asset, type By, type Entry, type Facets, type FilterKey, type Filters, type Index, type Item, type Project, type Tree, type ViewName } from './types';

const EMPTY: Index = { days: [], s: [], r: [], t: '', k: '' };
export const SIZES = [110, 150, 200, 270, 360];

async function get<T>(path: string, params: Record<string, string> = {}): Promise<T> {
  const r = await fetch(`/api/${path}?${new URLSearchParams(params)}`);
  if (!r.ok) throw new Error(await r.text());
  return r.json();
}

class App {
  projects = $state.raw<Project[]>([]);
  project = $state('');
  text = $state('');
  filters = $state<Filters>({});
  hideCommits = $state(localStorage.hideCommits === '1');
  size = $state(Number(localStorage.size ?? 2));
  view = $state<ViewName>('timeline');
  /** Lanes of the branch view. */
  by = $state<By>('branch');

  index = $state.raw<Index>(EMPTY);
  tree = $state.raw<Tree | null>(null);
  facets = $state.raw<Facets | null>(null);
  items = new SvelteMap<number, Item>();
  /** Entries that appeared while the page was open. */
  fresh = $state.raw(new Set<number>());

  status = $state<'loading' | 'ready' | 'offline'>('loading');
  error = $state('');

  /** Entry shown in the lightbox. */
  open = $state.raw<Entry | null>(null);
  /** Tile that morphs into the lightbox, or back. */
  hero = $state(0);
  /** Entry beside the open one in the before/after view. null = not comparing, '' = not chosen yet. */
  vs = $state<string | null>(null);
  replay = $state(false);
  /** Entries whose pictures glide along while the view changes. */
  fly = $state.raw(new Set<number>());

  /** On screen right now; set by the grid. */
  visible: number[] = [];
  /** Set by the grid. */
  reveal: (seq: number) => void = () => {};
  onscreen: () => number[] = () => [];
  /** Entry at the top edge, and how far from it. Outlives the grid, so each view continues where the last one was. */
  anchor = { seq: 0, dy: 0 };

  #asked = new Set<number>();
  #run = 0;
  #reload = 0;
  #places: Map<number, number> | null = null;

  get filtered(): boolean {
    return !!this.text.trim() || FILTERS.some((f) => this.filters[f]);
  }

  async start() {
    this.#readUrl();
    addEventListener('popstate', () => this.#fromUrl());
    await this.loadProjects();
    // `devreel open` in a new project names one that has no entries yet: wait for them, show no other.
    if (!this.project) this.project = this.projects[0]?.id ?? '';
    await Promise.all([this.load(), this.#openFromUrl()]);
    this.#listen();
  }

  async loadProjects() {
    try {
      this.projects = await get<Project[]>('projects');
    } catch {
      this.status = 'offline';
    }
  }

  #params(): Record<string, string> {
    const p: Record<string, string> = { p: this.project };
    if (this.text.trim()) p.text = this.text.trim();
    for (const f of FILTERS) if (this.filters[f]) p[f] = this.filters[f]!;
    return p;
  }

  async load(live = false) {
    if (!this.project) {
      this.status = 'ready';
      return;
    }
    const run = ++this.#run;
    try {
      const { ix, tree } = await this.#fetch(this.view, this.by);
      if (run !== this.#run) return; // a newer search is on its way
      if (live) {
        const old = new Set(this.index.s);
        this.fresh = new Set(ix.s.filter((s) => !old.has(s)));
        this.#recheck();
      } else {
        this.fresh = new Set();
      }
      this.#places = null;
      this.index = ix;
      this.tree = tree;
      this.status = 'ready';
      this.error = '';
    } catch (e) {
      if (run !== this.#run) return;
      // No answer at all means the daemon is gone; a message means a bad filter value.
      if (e instanceof TypeError) this.status = 'offline';
      else {
        this.status = 'ready';
        this.error = this.projects.some((p) => p.id === this.project) ? (e as Error).message : '';
        this.index = EMPTY;
      }
    }
    get<Facets>('facets', { p: this.project }).then((f) => (this.facets = f), () => {});
  }

  async #fetch(view: ViewName, by: By) {
    const params = this.#params();
    if (this.hideCommits) params.hide_commits = '1';
    const [ix, tree] = await Promise.all([
      get<Index>('index', view === 'branches' ? { ...params, lanes: by } : view === 'activity' ? { ...params, lanes: 'agent' } : params),
      view === 'tree' ? get<Tree>('tree', params) : null,
    ]);
    return { ix, tree };
  }

  /** Loads first, then switches, so there is no empty moment in between. */
  async setView(view: ViewName, by = this.by) {
    if (view === this.view && by === this.by) return;
    const run = ++this.#run;
    const got = await this.#fetch(view, by).catch(() => null);
    if (run !== this.#run) return;
    await this.#transition(
      () => (this.fly = new Set(this.onscreen().slice(0, 40))),
      () => {
        this.view = view;
        this.by = by;
        if (got) {
          this.#places = null;
          this.fresh = new Set();
          this.index = got.ix;
          this.tree = got.tree;
        }
      },
      () => (this.fly = new Set()),
    );
    history.pushState(null, '', this.#url());
    if (!got) this.load();
  }

  /** Loads what the grid is about to show. */
  async want(seqs: number[]) {
    const need = seqs.filter((s) => !this.items.has(s) && !this.#asked.has(s)).slice(0, 400);
    if (!need.length) return;
    const project = this.project;
    need.forEach((s) => this.#asked.add(s));
    try {
      const got = await get<Item[]>('items', { p: project, s: need.join() });
      if (project === this.project) for (const i of got) this.items.set(i.seq, i);
    } catch {
      /* asked again on the next scroll */
    }
    need.forEach((s) => this.#asked.delete(s));
  }

  /** Amended commits and deletions change or reuse entry numbers, so loaded details may be old. */
  #recheck() {
    const shown = new Set(this.visible);
    for (const s of this.items.keys()) if (!shown.has(s)) this.items.delete(s);
    if (!shown.size) return;
    get<Item[]>('items', { p: this.project, s: [...shown].slice(0, 400).join() }).then(
      (l) => l.forEach((i) => this.items.set(i.seq, i)),
      () => {},
    );
  }

  place(seq: number): number {
    this.#places ??= new Map(this.index.s.map((s, i) => [s, i]));
    return this.#places.get(seq) ?? -1;
  }

  async pick(project: string) {
    if (project === this.project) return;
    this.project = project;
    this.text = '';
    this.filters = {};
    this.#clear();
    history.pushState(null, '', this.#url());
    await this.load();
  }

  #clear() {
    this.items.clear();
    this.index = EMPTY;
    this.tree = null;
    this.anchor = { seq: 0, dy: 0 };
    this.facets = null;
    this.status = 'loading';
  }

  setText(text: string) {
    this.text = text;
    this.#changed();
  }

  setFilter(key: FilterKey, value?: string) {
    this.filters = { ...this.filters, [key]: value };
    this.#changed();
  }

  /** From the lightbox or the tree: shows the entries with just this. */
  filterOnly(key: FilterKey, value: string) {
    const tree = this.view === 'tree';
    const back = !tree || !!this.open;
    this.open = null;
    // What the tree shows was found with the other filters, so they stay.
    if (back) this.text = '';
    this.filters = back ? { [key]: value } : { ...this.filters, [key]: value };
    this.anchor = { seq: 0, dy: 0 };
    if (tree || this.view === 'activity') {
      this.setView('timeline');
      return;
    }
    history.replaceState(null, '', this.#url());
    this.load();
  }

  /** From the activity view: the timeline at that day. */
  goDay(date: string) {
    let i = 0;
    for (const [d, n] of this.index.days) {
      if (d === date) break;
      i += n;
    }
    this.anchor = { seq: this.index.s[i], dy: HEAD };
    this.setView('timeline');
  }

  /** Address of the devlog page, with the same filters. */
  get story(): string {
    const p = this.#params();
    if (this.hideCommits) p.hide_commits = '1';
    return `/story?${new URLSearchParams(p)}`;
  }

  clearFilters() {
    this.text = '';
    this.filters = {};
    this.#changed();
  }

  toggleCommits() {
    this.hideCommits = !this.hideCommits;
    localStorage.hideCommits = this.hideCommits ? '1' : '';
    this.load();
  }

  setSize(n: number) {
    this.size = Math.max(0, Math.min(SIZES.length - 1, n));
    localStorage.size = this.size;
  }

  #changed() {
    history.replaceState(history.state, '', this.#url());
    this.load();
  }

  // ---- lightbox

  /** Where the arrow keys are heading: held down, they run ahead of the loading. 0 = the open entry. */
  #goal = 0;
  #ticket = 0;

  versions(subject: string): Promise<Item[]> {
    return get<Item[]>('versions', { p: this.project, subject }).catch(() => []);
  }

  setVs(id: string | null) {
    this.vs = id;
    history.replaceState(history.state, '', this.#url());
  }

  async show(id: string, mode: 'open' | 'step' = 'open', comparing = false) {
    const ticket = ++this.#ticket;
    let entry: Entry;
    try {
      entry = await get<Entry>('entry', { p: this.project, id });
    } catch {
      return;
    }
    if (ticket !== this.#ticket) return; // something newer was asked for
    this.#goal = 0;
    if (!comparing && id !== this.open?.id) this.vs = null;
    if (mode === 'step') {
      this.open = entry;
      history.replaceState({ inside: history.state?.inside }, '', this.#url());
      return;
    }
    await this.#morph(entry.seq, () => (this.open = entry));
    history.pushState({ inside: true }, '', this.#url());
  }

  async step(by: number) {
    if (!this.open) return;
    const i = this.place(this.#goal || this.open.seq);
    const seq = this.index.s[i < 0 ? 0 : i + by];
    if (seq === undefined) return;
    this.#goal = seq;
    if (!this.items.has(seq)) await this.want([seq]);
    if (this.#goal !== seq || !this.open) return;
    const id = this.items.get(seq)?.id;
    if (id) await this.show(id, 'step');
  }

  close() {
    if (history.state?.inside) history.back();
    else {
      this.#hide();
      history.replaceState(null, '', this.#url(''));
    }
  }

  async #hide() {
    if (!this.open) return;
    const { seq, id } = this.open;
    this.#goal = 0;
    this.#ticket++;
    this.reveal(seq);
    await this.#morph(seq, () => {
      this.open = null;
      this.vs = null;
    });
    await tick();
    // Keyboard users continue where they were.
    const link = `a[href$="&e=${id}"]`;
    (document.querySelector<HTMLElement>(`.from${link.slice(1)}`) ?? document.querySelector<HTMLElement>(`.page ${link}`))?.focus({ preventScroll: true });
  }

  /** The tile grows into the lightbox. Browsers without view transitions switch at once. */
  async #morph(seq: number, change: () => void) {
    await this.#transition(() => (this.hero = seq), change, () => (this.hero = 0));
  }

  async #transition(before: () => void, change: () => void, after: () => void) {
    if (!document.startViewTransition || matchMedia('(prefers-reduced-motion: reduce)').matches || document.hidden) {
      change();
      return;
    }
    before();
    await tick();
    const t = document.startViewTransition(async () => {
      change();
      await tick();
      await tick(); // the grid scrolls into place after the first
    });
    t.finished.finally(after);
    await t.updateCallbackDone;
  }

  // ---- address bar

  #url(entry = this.open?.id ?? ''): string {
    const p = new URLSearchParams(this.#params());
    if (this.view !== 'timeline') p.set('v', this.view);
    if (this.view === 'branches' && this.by === 'agent') p.set('by', 'agent');
    if (entry) p.set('e', entry);
    if (entry && this.vs) p.set('vs', this.vs);
    return `?${p}`;
  }

  #readUrl() {
    const p = new URLSearchParams(location.search);
    this.project = p.get('p') ?? this.project;
    this.text = p.get('text') ?? '';
    const v = p.get('v');
    this.view = v === 'tree' || v === 'branches' || v === 'activity' ? v : 'timeline';
    this.by = p.get('by') === 'agent' ? 'agent' : 'branch';
    this.filters = Object.fromEntries(FILTERS.flatMap((f) => (p.get(f) ? [[f, p.get(f)!]] : [])));
  }

  async #fromUrl() {
    const state = () => JSON.stringify([this.#params(), this.view, this.by]);
    const before = state();
    const project = this.project;
    this.#readUrl();
    if (this.project !== project) this.#clear();
    if (state() !== before) this.load();
    await this.#openFromUrl();
  }

  async #openFromUrl() {
    const id = new URLSearchParams(location.search).get('e');
    if (!id) return this.#hide();
    if (id === this.open?.id) return;
    try {
      const entry = await get<Entry>('entry', { p: this.project, id });
      this.vs = entry.subject ? new URLSearchParams(location.search).get('vs') : null;
      this.open = entry;
    } catch {
      /* deleted meanwhile: show the timeline */
    }
  }

  // ---- live updates

  #listen() {
    const es = new EventSource('/api/events');
    let lost = false;
    es.onopen = () => {
      if (lost) this.#refresh();
      lost = false;
      if (this.status === 'offline') this.status = 'ready';
    };
    es.onerror = () => {
      lost = true;
      this.status = 'offline';
      // The browser gives up after some errors; a restarted daemon is worth waiting for.
      if (es.readyState === EventSource.CLOSED) setTimeout(() => this.#listen(), 2000);
    };
    es.onmessage = (m) => {
      const { p, hash } = JSON.parse(m.data) as { p?: string; hash?: string };
      if (!this.project && p) this.project = p;
      if (p && p !== this.project) return this.#refreshProjects();
      if (hash) this.#previewReady(hash);
      else this.#refresh();
    };
  }

  #previewReady(hash: string) {
    const seqs = [...this.items.values()].filter((i) => i.m?.hash === hash).map((i) => i.seq);
    if (seqs.length) {
      get<Item[]>('items', { p: this.project, s: seqs.join() }).then((l) => l.forEach((i) => this.items.set(i.seq, i)), () => {});
    }
    if (this.open?.media.some((m: Asset) => m.hash === hash)) this.show(this.open.id, 'step');
    this.#refresh(); // size may be known only now
  }

  #refresh() {
    clearTimeout(this.#reload);
    this.#reload = window.setTimeout(() => this.load(true), 120);
    this.#refreshProjects();
  }

  #projectsTimer = 0;
  #refreshProjects() {
    clearTimeout(this.#projectsTimer);
    this.#projectsTimer = window.setTimeout(() => this.loadProjects(), 1000);
  }
}

export const app = new App();

export const thumb = (hash: string, kind: string) => `/thumb/${app.project}/${hash}-${kind}`;
export const original = (hash: string) => `/media/${app.project}/${hash}`;

/** Smallest preview that still looks sharp at `px` device pixels on the long side. */
export function thumbFor(m: Asset, px: number): string {
  const long = Math.max(m.w ?? 0, m.h ?? 0);
  const best = long > 512 ? 1600 : long > 256 ? 512 : 256;
  const tier = px <= 256 ? 256 : px <= 640 ? 512 : 1600;
  return thumb(m.hash, `${Math.min(best, tier)}.webp`);
}

/** Formats every browser shows. */
export const isNative = (m: Asset) => /^image\/(png|jpeg|gif|webp|avif|svg\+xml|bmp)$/.test(m.mime);

/** For full size. Up to 1600 px the original is as light as a preview, and lossless. */
export function sharpFor(m: Asset): string {
  const long = Math.max(m.w ?? 0, m.h ?? 0);
  if (isNative(m) && (long <= 1600 || m.mime === 'image/svg+xml' || m.mime === 'image/gif')) return original(m.hash);
  return thumb(m.hash, long > 512 ? '1600.webp' : long > 256 ? '512.webp' : '256.webp');
}
