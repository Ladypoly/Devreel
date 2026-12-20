<script lang="ts">
  import { onMount } from 'svelte';
  import { app } from './app.svelte';
  import Agent from './Agent.svelte';
  import { agentColor, dateOf, dayTitle, monthName } from './format';

  const GAP = 3;
  const LEFT = 40; // weekday names
  const TOP = 24; // month names
  const DAY = 86_400_000;
  const WEEKDAYS = ['Mon', '', 'Wed', '', 'Fri', '', ''];

  interface Day {
    date: string;
    n: number;
    by: [string, number][];
    marks: number;
  }

  let box: HTMLDivElement;
  let width = $state(0);
  let only = $state(''); // one agent
  let tip = $state<{ x: number; y: number; day: Day } | null>(null);

  /** Entries per day and agent, straight from the index. */
  const days = $derived.by(() => {
    const ix = app.index;
    const out = new Map<string, Day>();
    if (!ix.l || !ix.lanes) return out;
    let i = 0;
    for (const [date, count] of ix.days) {
      const n = new Array<number>(ix.lanes.length).fill(0);
      let marks = 0;
      for (const end = i + count; i < end; i++) {
        n[ix.l[i]]++;
        if (ix.k[i] === 'm' || ix.k[i] === 'r') marks++;
      }
      const by = n.flatMap((v, a): [string, number][] => (v ? [[ix.lanes![a].name, v]] : [])).sort((a, b) => b[1] - a[1]);
      out.set(date, { date, n: count, by, marks });
    }
    return out;
  });
  const agents = $derived.by(() => {
    const n = new Map<string, number>();
    for (const d of days.values()) for (const [a, v] of d.by) n.set(a, (n.get(a) ?? 0) + v);
    return [...n].sort((a, b) => b[1] - a[1]);
  });
  const pick = $derived(agents.some(([a]) => a === only) ? only : '');
  const value = (d?: Day) => (d ? (pick ? (d.by.find(([a]) => a === pick)?.[1] ?? 0) : d.n) : 0);

  /** Highest count of each shade. Quarters of the active days, so one wild day does not turn all others pale. */
  const shades = $derived.by(() => {
    const v = [...days.values()].map(value).filter(Boolean).sort((a, b) => a - b);
    return v.length ? [...new Set([0.25, 0.5, 0.75, 1].map((f) => v[Math.ceil(v.length * f) - 1]))] : [];
  });
  const least = $derived(Math.min(...[...days.values()].map(value).filter(Boolean)));
  const color = $derived(pick ? agentColor(pick) : 'var(--lane0)');
  const MIX = [[], [100], [50, 100], [42, 68, 100], [34, 54, 76, 100]];
  const fill = (n: number) => `color-mix(in oklab, ${color} ${MIX[shades.length][shades.findIndex((s) => n <= s)]}%, var(--bg))`;

  const iso = (d: Date) => `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
  const num = (date: string) => Math.round(dateOf(date).getTime() / DAY);
  const plus = (d: Date, n: number) => new Date(d.getFullYear(), d.getMonth(), d.getDate() + n);

  /** Newest first. A block holds whole months, as many as fit, and at most a year. */
  const blocks = $derived.by(() => {
    const dates = app.index.days;
    if (!dates.length || !width) return [];
    const first = dateOf(dates[dates.length - 1][0]);
    const last = dateOf(dates[0][0]);
    const same = first.getFullYear() === last.getFullYear();
    const span = [12, 6, 4, 3, 2].find((m) => (width - LEFT) / (m * 4.42 + 1) >= 11 + GAP) ?? 1;
    const out = [];
    for (let y = last.getFullYear(); y >= first.getFullYear(); y--) {
      // A project of a few months fills the width instead of drawing an empty year.
      const from = same ? first.getMonth() : 0;
      const to = same ? last.getMonth() : 11;
      for (let m = from + Math.floor((to - from) / span) * span; m >= from; m -= span) {
        const start = new Date(y, m, 1);
        const end = new Date(y, Math.min(m + span, to + 1), 0);
        if (start > last || end < first) continue;
        const lead = (start.getDay() + 6) % 7;
        const count = Math.round((end.getTime() - start.getTime()) / DAY) + 1;
        const cells = Array.from({ length: count }, (_, i) => ({ date: iso(plus(start, i)), col: Math.floor((i + lead) / 7), row: (i + lead) % 7 }));
        const names = cells.filter((c) => c.date.endsWith('-01')).map((c) => ({ col: c.col + (c.row && c.col ? 1 : 0), text: monthName.format(dateOf(c.date)) }));
        out.push({ key: cells[0].date, year: y, cells, names, cols: cells[cells.length - 1].col + 1 });
      }
    }
    return out;
  });
  const size = $derived(Math.max(9, Math.min(40, Math.floor((width - LEFT) / Math.max(1, ...blocks.map((b) => b.cols)) - GAP))));
  const pitch = $derived(size + GAP);

  const facts = $derived.by(() => {
    const on = [...days.values()].filter((d) => value(d));
    let best = on[0];
    let run = 0;
    let longest = 0;
    let before = 0;
    for (const d of on) {
      if (value(d) > value(best)) best = d;
      const t = num(d.date);
      run = before - t === 1 ? run + 1 : 1;
      longest = Math.max(longest, run);
      before = t;
    }
    return best && { active: on.length, longest, best };
  });

  function key(e: KeyboardEvent) {
    const by = { ArrowLeft: -7, ArrowRight: 7, ArrowUp: -1, ArrowDown: 1 }[e.key];
    const here = (e.target as HTMLElement).dataset.date;
    if (!by || !here) return;
    e.preventDefault();
    // To the next day with entries in that direction.
    const goal = iso(plus(dateOf(here), by));
    const all = [...days.values()].filter((d) => value(d)).map((d) => d.date); // newest first
    const to = by > 0 ? all.findLast((d) => d >= goal) : all.find((d) => d <= goal);
    if (to) box.querySelector<HTMLElement>(`[data-date="${to}"]`)?.focus();
  }
  function show(e: Event, day: Day) {
    const r = (e.currentTarget as Element).getBoundingClientRect();
    tip = { x: Math.max(100, Math.min(innerWidth - 100, r.left + r.width / 2)), y: r.top, day };
  }

  onMount(() => {
    const measure = () => (width = box.clientWidth - 2 * parseFloat(getComputedStyle(box).paddingLeft));
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(box);
    return () => ro.disconnect();
  });
  app.reveal = () => {};
  app.onscreen = () => [];
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="box" bind:this={box} onscroll={() => (tip = null)} onkeydown={key}>
  <div class="agents" role="group" aria-label="Agent">
    <button aria-pressed={!pick} onclick={() => (only = '')}>Everyone <small>{app.index.s.length.toLocaleString('en')}</small></button>
    {#each agents as [a, n] (a)}
      <button aria-pressed={pick === a} onclick={() => (only = pick === a ? '' : a)}><Agent name={a} /> <small>{n.toLocaleString('en')}</small></button>
    {/each}
  </div>
  {#if facts}
    <p class="facts">
      <b>{facts.active}</b> active {facts.active === 1 ? 'day' : 'days'}, at most <b>{facts.longest}</b> in a row. Busiest was {dayTitle(facts.best.date)} with <b>{value(facts.best).toLocaleString('en')}</b>.
    </p>
  {/if}
  {#each blocks as b, i (b.key)}
    {#if b.year !== blocks[i - 1]?.year}<h2>{b.year}</h2>{/if}
    <div class="grid" style:--s="{size}px" style:width="{b.cols * pitch + LEFT}px" style:height="{7 * pitch + TOP}px">
      {#each b.names as n (n.col)}<span style:left="{LEFT + n.col * pitch}px">{n.text}</span>{/each}
      {#each WEEKDAYS as d, r (r)}{#if d}<span style:top="{TOP + r * pitch}px" style:line-height="{size}px">{d}</span>{/if}{/each}
      {#each b.cells as c (c.date)}
        {const d = $derived(days.get(c.date))}
        {const n = $derived(value(d))}
        {#if d && n}
          <button
            data-date={c.date}
            tabindex={c.date === facts?.best.date ? 0 : -1}
            style:left="{LEFT + c.col * pitch}px"
            style:top="{TOP + c.row * pitch}px"
            style:background={fill(n)}
            aria-label="{dayTitle(c.date)}: {n} {n === 1 ? 'entry' : 'entries'}{d.marks ? ', with a milestone or release' : ''}"
            onclick={() => app.goDay(c.date)}
            onpointerenter={(e) => show(e, d)}
            onpointerleave={() => (tip = null)}
            onfocus={(e) => show(e, d)}
            onblur={() => (tip = null)}
          >{#if d.marks && !pick}<i></i>{/if}</button>
        {:else}
          <u style:left="{LEFT + c.col * pitch}px" style:top="{TOP + c.row * pitch}px"></u>
        {/if}
      {/each}
    </div>
  {/each}
  {#if shades.length}
    <div class="key">
      {#each shades as s, i (s)}
        {const low = $derived(i ? shades[i - 1] + 1 : least)}
        <span><i style:background={fill(s)}></i>{low === s ? s : `${low} to ${s}`}</span>
      {/each}
      <span>entries a day</span>
      {#if !pick}<span><i class="mark"></i>milestone or release</span>{/if}
    </div>
  {/if}
</div>
{#if tip}
  <div class="tip" style:left="{tip.x}px" style:top="{tip.y}px">
    <b>{dayTitle(tip.day.date)}</b>
    {#each tip.day.by.slice(0, 6) as [a, n] (a)}<span><Agent name={a} /><em>{n}</em></span>{/each}
  </div>
{/if}

<style>
  .box { flex: 1; min-height: 0; overflow: auto; padding: 14px 24px 60px; scrollbar-width: thin; scrollbar-color: var(--line) transparent; }
  .agents { display: flex; flex-wrap: wrap; gap: 6px; }
  .agents button { display: flex; align-items: center; gap: 8px; height: 34px; padding: 0 14px; border-radius: 17px; background: var(--card); font-weight: 550; }
  .agents button:hover { background: var(--card-up); }
  .agents [aria-pressed='true'] { box-shadow: inset 0 0 0 2px var(--text); }
  small { color: var(--faint); font-size: 13px; font-weight: 500; }
  .facts { margin: 22px 0 0; color: var(--soft); font-size: 16px; }
  .facts b { color: var(--text); font-weight: 650; }
  h2 { margin: 34px 0 10px; font-size: 22px; letter-spacing: -0.02em; }
  .grid { position: relative; margin-bottom: 18px; }
  .grid span { position: absolute; left: 0; top: 0; font-size: 12px; color: var(--faint); }
  .grid button, u { position: absolute; width: var(--s); height: var(--s); border-radius: 4px; }
  u { background: color-mix(in oklab, var(--faint) 16%, var(--bg)); }
  .grid button { display: grid; place-items: center; transition: scale 0.12s; }
  .grid button:hover { scale: 1.18; }
  .grid button i, .key .mark { width: 8px; height: 8px; border-radius: 50%; background: var(--milestone); box-shadow: 0 0 0 1.5px var(--bg); }
  .key { display: flex; flex-wrap: wrap; align-items: center; gap: 8px 18px; margin-top: 8px; color: var(--soft); font-size: 13px; }
  .key span { display: inline-flex; align-items: center; gap: 8px; }
  .key i { width: 14px; height: 14px; border-radius: 3px; }
  .tip { position: fixed; z-index: 6; translate: -50% calc(-100% - 9px); display: grid; gap: 4px; min-width: 170px; padding: 10px 14px; border-radius: 12px; background: var(--card-up); box-shadow: var(--shade); pointer-events: none; font-size: 13px; }
  .tip span { display: flex; align-items: center; }
  .tip em { margin-left: auto; padding-left: 18px; font-style: normal; font-weight: 600; font-variant-numeric: tabular-nums; }
  @media (max-width: 560px) { .box { padding-inline: 10px; } }
</style>
