<script lang="ts">
  import { app } from './app.svelte';
  import type { Graph, Lane } from './graph';
  import type { Layout } from './layout';

  let { L, G, gap, from, to, y0, y1 }: { L: Layout; G: Graph; gap: number; from: number; to: number; y0: number; y1: number } = $props();

  const CURVE = 46;
  let hot = $state<Lane | null>(null);

  const x = (l: Lane) => 6 + gap * (l.col + 0.5);
  const at = (i: number) => L.y[i] + L.h[i] / 2;
  const lane = (i: number) => G.lanes[app.index.l![i]];
  // Millions of pixels from the top, SVG coordinates lose precision: draw relative to the window.
  const cut = (y: number) => Math.max(-300, Math.min(y1 - y0 + 300, y - y0));

  const lines = $derived(
    G.lanes
      .filter((l) => at(l.newest) < y1 && at(l.bottom) > y0)
      .map((l) => {
        let d = `M${x(l)} ${cut(at(l.newest))}V${cut(at(l.oldest))}`;
        if (l.fork !== null) {
          const end = at(l.fork);
          const bend = Math.max(at(l.oldest), end - CURVE);
          const half = (bend + end) / 2;
          const x2 = x(lane(l.fork));
          d += `V${cut(bend)}C${x(l)} ${cut(half)} ${x2} ${cut(half)} ${x2} ${cut(end)}`;
        }
        return { id: `l${app.index.l![l.newest]}`, l, d };
      }),
  );
  const joins = $derived(
    G.merges
      .filter(([i, j]) => at(i) < y1 && at(j) > y0)
      .map(([i, j]) => {
        const l = lane(j);
        const start = at(i);
        const bend = Math.min(at(j), start + CURVE);
        const half = (start + bend) / 2;
        const x1 = x(lane(i));
        return { id: `${i}-${j}`, l, d: `M${x1} ${cut(start)}C${x1} ${cut(half)} ${x(l)} ${cut(half)} ${x(l)} ${cut(bend)}V${cut(at(j))}` };
      }),
  );
  /** The first column last: curves that leave it must not cut it. */
  const paths = $derived([...lines, ...joins].sort((a, b) => b.l.col - a.l.col));
  const dots = $derived(Array.from({ length: Math.max(0, to - from) }, (_, k) => from + k));
  const pick = (l: Lane) => l.name && app.setFilter(app.by, l.name);
  const dim = (l: Lane) => ({ dim: hot && hot !== l });
</script>

<svg style:transform="translateY({y0}px)" width={12 + gap * G.cols} height={y1 - y0} aria-hidden="true">
  {#each paths as p (p.id)}
    {#if p.l.col}<path d={p.d} class="under" />{/if}
    <path d={p.d} stroke={p.l.color} stroke-dasharray={p.l.dash} class={dim(p.l)} />
  {/each}
  {#each dots as i (i)}
    {const l = $derived(lane(i))}
    {const k = $derived(app.index.k[i])}
    {#if k === 'm' || k === 'r'}
      <circle cx={x(l)} cy={at(i) - y0} r={Math.min(8, gap / 2.4)} fill="var(--{k === 'm' ? 'milestone' : 'release'})" class={['ring', dim(l)]} />
    {:else if k === 'c'}
      <circle cx={x(l)} cy={at(i) - y0} r={Math.min(4, gap / 4)} fill="var(--bg)" stroke={l.color} stroke-width="2" class={dim(l)} />
    {:else}
      <circle cx={x(l)} cy={at(i) - y0} r={Math.min(6, gap / 3)} fill={l.color} class={['ring', dim(l)]} />
    {/if}
  {/each}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  {#each lines as p (p.id)}
    <path d={p.d} class="hit" onpointerenter={() => (hot = p.l)} onpointerleave={() => (hot = null)} onclick={() => pick(p.l)}><title>{p.l.name || 'No branch'}: {p.l.n.toLocaleString('en')} entries</title></path>
  {/each}
</svg>

<style>
  svg { position: absolute; left: 0; top: 0; overflow: hidden; }
  path { fill: none; stroke-width: 2.25; transition: opacity 0.15s; }
  /* A gap where one line passes behind another. */
  .under { stroke: var(--bg); stroke-width: 6; }
  .ring { stroke: var(--bg); stroke-width: 2; }
  .dim { opacity: 0.22; }
  .hit { stroke: transparent; stroke-width: 14; cursor: pointer; }
</style>
