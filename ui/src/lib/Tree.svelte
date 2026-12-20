<script lang="ts">
  import { onMount } from 'svelte';
  import { app } from './app.svelte';
  import Icon from './Icon.svelte';
  import Pic from './Pic.svelte';
  import { ago, span } from './format';
  import type { Node } from './types';

  const HEIGHTS = [52, 68, 92, 124, 168];
  const BAR = 5;

  let wrap: HTMLDivElement;
  let box = $state<HTMLDivElement>();
  let top = $state(0);
  let view = $state(0);
  let width = $state(0);
  let moving = $state(false);
  /** The row whose picture opened the lightbox: one entry can appear in several rows. */
  let from = $state('');

  const H = $derived(HEIGHTS[app.size]);
  const kids = $derived.by(() => {
    const out = new Map<string, Node[]>();
    for (const n of app.tree?.nodes ?? []) {
      const up = n.t.includes('/') ? n.t.slice(0, n.t.lastIndexOf('/')) : '';
      if (n.t) out.set(up, [...(out.get(up) ?? []), n]);
    }
    // What was worked on last comes first.
    for (const l of out.values()) l.sort((a, b) => b.last - a.last || a.t.localeCompare(b.t));
    return out;
  });
  const untagged = $derived(app.tree?.nodes.find((n) => !n.t));

  /** Open by default while everything fits on a few screens. */
  const wide = $derived((app.tree?.nodes.length ?? 0) <= 60);
  let toggled = $state.raw(new Set<string>());
  const isOpen = (t: string) => toggled.has(t) !== wide;

  const rows = $derived.by(() => {
    const out: { n: Node; depth: number; more: boolean }[] = [];
    const walk = (up: string, depth: number) => {
      for (const n of kids.get(up) ?? []) {
        const more = kids.has(n.t);
        out.push({ n, depth, more });
        if (more && isOpen(n.t)) walk(n.t, depth + 1);
      }
    };
    walk('', 0);
    if (untagged && out.length) out.push({ n: untagged, depth: 0, more: false });
    return out;
  });
  const first = $derived(Math.max(0, Math.floor((top - 300) / H)));
  const shown = $derived(rows.slice(first, Math.ceil((top + view + 300) / H)));

  $effect(() => {
    const seqs = [...new Set(shown.flatMap((r) => (r.n.s.length ? r.n.s : [r.n.e])))];
    app.visible = seqs;
    app.want(seqs);
  });
  app.reveal = () => {};

  let calm = 0;
  function toggle(t: string) {
    const s = new Set(toggled);
    if (!s.delete(t)) s.add(t);
    toggled = s;
    moving = true;
    clearTimeout(calm);
    calm = window.setTimeout(() => (moving = false), 300);
  }
  function key(e: KeyboardEvent, t: string, more: boolean) {
    if (more && ((e.key === 'ArrowRight' && !isOpen(t)) || (e.key === 'ArrowLeft' && isOpen(t)))) toggle(t);
    else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      const all = [...wrap.querySelectorAll<HTMLElement>('.name')].sort((a, b) => Number(a.dataset.i) - Number(b.dataset.i));
      all[all.indexOf(e.currentTarget as HTMLElement) + (e.key === 'ArrowDown' ? 1 : -1)]?.focus();
    } else return;
    e.preventDefault();
  }
  function open(e: MouseEvent, t: string, id: string) {
    if (e.ctrlKey || e.metaKey || e.shiftKey || e.button) return;
    e.preventDefault();
    from = t;
    app.show(id);
  }

  // ---- activity

  let tip = $state<{ x: number; y: number; text: string } | null>(null);
  const bars = (n: Node) => {
    const max = Math.max(4, ...n.spark); // one entry is not a peak
    const h = Math.min(44, H - 24);
    return n.spark.map((v, i) => (v ? `M${i * BAR + 1.5} ${h}V${(h - Math.max(2, (v / max) * h)).toFixed(1)}` : '')).join('');
  };
  function hover(e: PointerEvent, n: Node) {
    const b = (e.currentTarget as Element).getBoundingClientRect();
    const i = Math.min(n.spark.length - 1, Math.max(0, Math.floor((e.clientX - b.left) / BAR)));
    const step = (app.tree!.to - app.tree!.from) / n.spark.length;
    const start = app.tree!.from + i * step;
    tip = { x: b.left + i * BAR, y: b.top, text: `${span(start, start + step)}: ${n.spark[i]} ${n.spark[i] === 1 ? 'entry' : 'entries'}` };
  }

  const ratio = (seq: number) => {
    const m = app.items.get(seq)?.m;
    return Math.min(1.9, Math.max(0.6, (m?.w || 16) / (m?.h || 9)));
  };

  onMount(() => {
    const measure = () => ([view, width] = [wrap.clientHeight, wrap.clientWidth]);
    measure(); // now, so that the view change has something to show
    const ro = new ResizeObserver(measure);
    ro.observe(wrap);
    return () => ro.disconnect();
  });
</script>

<div class="wrap" bind:this={wrap}>
  {#if rows.length}
    <div class="head"><span>Tag</span>{#if app.tree}<span>{span(app.tree.from, app.tree.to)}</span>{/if}<span>Latest pictures</span></div>
    <div class="box" bind:this={box} onscroll={() => { top = box!.scrollTop; tip = null; }}>
      <ul class={{ moving }} style:height="{rows.length * H + 60}px">
        {#each shown as { n, depth, more }, k (n.t)}
          {const i = $derived(first + k)}
          {const name = $derived(n.t.slice(n.t.lastIndexOf('/') + 1))}
          <li style:transform="translateY({i * H}px)" style:height="{H}px" style:--h="{H - 14}px">
            <div class="tag" style:padding-left="{depth * 26}px">
              {#each { length: depth } as _, d (d)}<i class="guide" style:left="{d * 26 + 15}px"></i>{/each}
              {#if more}
                <button class={['round', { open: isOpen(n.t) }]} tabindex="-1" onclick={() => toggle(n.t)} aria-label="{isOpen(n.t) ? 'Close' : 'Open'} {n.t}"><Icon d="M9 6l6 6-6 6" size={18} /></button>
              {:else}<span class="gap"></span>{/if}
              <div class="what">
                {#if n.t}
                  <button class="name" data-i={i} onclick={() => app.filterOnly('tag', n.t)} onkeydown={(e) => key(e, n.t, more)} aria-expanded={more ? isOpen(n.t) : undefined} title="Show in timeline">{name}</button>
                {:else}<span class="name none">No tag</span>{/if}
                <small>{n.n.toLocaleString('en')} {n.n === 1 ? 'entry' : 'entries'}, {ago(n.last)}</small>
              </div>
              {#if n.bugs}<span class="bugs"><Icon d="M8 9a4 4 0 018 0v6a4 4 0 01-8 0V9zM9 6L7 3.5M15 6l2-2.5M8 11H3.5M8 15l-4 2.5M16 11h4.5M16 15l4 2.5" size={14} width={2} />{n.bugs} open</span>{/if}
            </div>
            <!-- svelte-ignore a11y_no_static_element_interactions -->
            <svg width={n.spark.length * BAR} height={Math.min(44, H - 24)} onpointermove={(e) => hover(e, n)} onpointerleave={() => (tip = null)} aria-hidden="true">
              <rect width="100%" height="100%" fill="transparent" /><rect class="base" y={Math.min(44, H - 24) - 1} width="100%" height="1" /><path d={bars(n)} />
            </svg>
            <div class="shots">
              {#each n.s as seq (seq)}
                {const item = $derived(app.items.get(seq))}
                <a class={{ from: from === n.t }} style:width="{Math.round((H - 14) * ratio(seq))}px" href="?p={app.project}&e={item?.id}" title={item?.title} aria-label={item?.title} onclick={(e) => item && open(e, n.t, item.id)} draggable="false">
                  {#if item?.m}<Pic {item} w={(H - 14) * ratio(seq)} h={H - 14} hero={from === n.t} />{/if}
                </a>
              {:else}
                {const item = $derived(app.items.get(n.e))}
                {#if item}<a class="only" href="?p={app.project}&e={item.id}" onclick={(e) => open(e, n.t, item.id)}>{item.title}</a>{/if}
              {/each}
            </div>
          </li>
        {/each}
      </ul>
    </div>
  {:else if app.tree}
    <div class="empty">
      <h1>No tags here</h1>
      <p>Tags with a slash build the tree, for example <code>devreel add "New menu" -t ui/menu</code></p>
    </div>
  {/if}
  {#if tip}<div class="tip" style:left="{Math.min(tip.x, width - 150)}px" style:top="{tip.y}px">{tip.text}</div>{/if}
</div>

<style>
  .wrap { position: relative; flex: 1; min-height: 0; display: flex; flex-direction: column; --cols: minmax(220px, 350px) 160px minmax(0, 1fr); }
  .head, li { display: grid; grid-template-columns: var(--cols); gap: 28px; align-items: center; }
  .head { padding: 10px 24px 8px; color: var(--faint); font-size: 12.5px; }
  .head span:first-child { padding-left: 36px; }
  .box { flex: 1; min-height: 0; overflow: hidden auto; padding: 0 24px; scrollbar-width: thin; scrollbar-color: var(--line) transparent; }
  ul { position: relative; margin: 0; padding: 0; list-style: none; }
  li { position: absolute; inset: 0 0 auto; }
  .moving li { transition: transform 0.26s cubic-bezier(0.2, 0.8, 0.2, 1); }
  .tag { position: relative; display: flex; align-items: center; height: 100%; min-width: 0; }
  .guide { position: absolute; top: 0; bottom: 0; width: 1px; background: var(--line); }
  .round { width: 32px; height: 32px; margin-right: 4px; }
  .round > :global(svg) { transition: rotate 0.2s; }
  .open > :global(svg) { rotate: 90deg; }
  .gap { width: 36px; flex: none; }
  .what { display: grid; min-width: 0; gap: 1px; }
  .name { text-align: left; font-size: 16px; font-weight: 600; letter-spacing: -0.01em; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  button.name:hover { text-decoration: underline; text-underline-offset: 3px; }
  .none { color: var(--soft); font-weight: 500; }
  small { color: var(--faint); font-size: 12.5px; font-variant-numeric: tabular-nums; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .bugs { display: inline-flex; align-items: center; gap: 5px; margin-left: auto; padding-left: 10px; flex: none; font-size: 12.5px; color: var(--text); }
  .bugs > :global(svg) { color: var(--bug); }
  .base { fill: var(--line); }
  path { stroke: var(--soft); stroke-width: 3; }
  .shots { display: flex; gap: 6px; min-width: 0; overflow: hidden; mask: linear-gradient(90deg, #000 calc(100% - 50px), transparent); }
  .shots a { position: relative; flex: none; border-radius: 6px; overflow: hidden; background: var(--card); }
  .shots a:not(.only) { height: var(--h); }
  .shots .only { height: auto; background: none; color: var(--soft); white-space: nowrap; text-overflow: ellipsis; flex: 0 1 auto; }
  .shots a:hover { filter: brightness(1.12); }
  .only:hover { text-decoration: underline; text-underline-offset: 3px; }
  .tip { position: fixed; translate: 0 calc(-100% - 8px); padding: 5px 11px; border-radius: 14px; background: var(--text); color: var(--bg); font-size: 12.5px; font-weight: 600; white-space: nowrap; pointer-events: none; z-index: 5; }
  .empty { flex: 1; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 12px; padding: 24px 24px 12vh; text-align: center; }
  .empty h1 { margin: 0; font-size: 28px; letter-spacing: -0.02em; }
  .empty p { margin: 0; color: var(--soft); }
  code { font: 13.5px var(--mono); background: var(--card); padding: 2px 7px; border-radius: 6px; }
  @media (max-width: 900px) { .wrap { --cols: minmax(0, 1fr) 160px 150px; } .head span:last-child { visibility: hidden; } .shots { justify-content: end; mask: none; } .shots a:not(:first-child) { display: none; } .shots .only { white-space: normal; max-height: 100%; } .head, .box { padding-inline: 10px; } }
  @media (max-width: 520px) { .wrap { --cols: minmax(0, 1fr) 124px; } li, .head { gap: 12px; } li svg, .head span:nth-child(2) { display: none; } li .round > :global(svg) { display: block; } }
</style>
