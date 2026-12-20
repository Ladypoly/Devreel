<script lang="ts">
  import { onMount, tick, untrack } from 'svelte';
  import { SIZES, app } from './app.svelte';
  import { HEAD, firstBelow, layout, list, type Layout } from './layout';
  import { dayLabel } from './format';
  import { graph } from './graph';
  import Lanes from './Lanes.svelte';
  import Row from './Row.svelte';
  import Scrubber from './Scrubber.svelte';
  import Tile from './Tile.svelte';
  import type { Index } from './types';

  const OVER = 500; // drawn beyond the screen edges

  let box: HTMLDivElement;
  let width = $state(0);
  let view = $state(0);
  let top = $state(0);
  let moving = $state(false);
  let unseen = $state(0);

  // Branches are the same entries in the same order, one per line, so both views share this.
  const G = $derived(app.view === 'branches' && app.index.l ? graph(app.index) : null);
  const gap = $derived(G ? Math.min(22, (width * 0.34) / G.cols) : 0);
  const side = $derived(G ? 14 + gap * G.cols : 0);
  const L = $derived(
    G ? list(app.index, Math.max(0, width - side), app.size) : layout(app.index, Math.max(0, width), width < 560 ? SIZES[app.size] * 0.62 : SIZES[app.size]),
  );
  /** Lines are drawn for a stretch, not for every scroll position. */
  const stretch = $derived(Math.floor((top - OVER) / 1000) * 1000);

  const rows = $derived.by(() => {
    const from = firstBelow(L.rows, (r) => r.y + r.h, top - OVER);
    const to = firstBelow(L.rows, (r) => r.y, top + view + OVER);
    return L.rows.slice(from, to);
  });
  const slots = $derived.by(() => {
    if (!rows.length) return [];
    const from = rows[0].from;
    const s = app.index.s;
    return Array.from({ length: rows[rows.length - 1].to - from }, (_, k) => ({ i: from + k, seq: s[from + k] }));
  });
  const days = $derived.by(() => {
    const line = SIZES[SIZES.length - 1] + HEAD; // a day starts at most one line above its first row
    const from = firstBelow(L.days, (d) => d.y, top - OVER - line);
    const to = firstBelow(L.days, (d) => d.y, top + view + OVER);
    return L.days.slice(from, to);
  });

  // ---- keep the same entry in place when the layout changes

  let last: { L: Layout; ix: Index } | null = null;

  function remember() {
    const r = L.rows[firstBelow(L.rows, (r) => r.y + r.h, top)];
    app.anchor = r && top > 40 ? { seq: app.index.s[r.from], dy: r.y - top } : { seq: 0, dy: 0 };
  }

  let calm = 0;
  function animate() {
    moving = true;
    clearTimeout(calm);
    calm = window.setTimeout(() => (moving = false), 420);
  }

  $effect.pre(() => {
    const now = { L, ix: app.index };
    untrack(() => {
      const before = last;
      last = now;
      if (!before || before.L === now.L) return;
      const i = app.anchor.seq ? app.place(app.anchor.seq) : -1;
      if (before.ix !== now.ix) {
        if (app.fresh.size && top > 40) unseen += app.fresh.size;
        if (top <= 40 && before.ix.s.length) animate();
      }
      const to = i >= 0 ? L.y[i] - app.anchor.dy : before.ix === now.ix ? top : 0;
      tick().then(() => {
        box.scrollTop = to;
        top = box.scrollTop;
      });
    });
  });

  app.reveal = (seq) => {
    const i = app.place(seq);
    if (i < 0) return;
    const y = L.y[i];
    if (y < top + 8 || y + L.h[i] > top + view - 8) {
      box.scrollTop = y - Math.max(HEAD, (view - L.h[i]) / 2);
      top = box.scrollTop;
      remember();
    }
  };

  app.onscreen = () => slots.filter(({ i }) => L.y[i] < top + view && L.y[i] + L.h[i] > top).map((s) => s.seq);

  // ---- load details

  let wait = 0;
  let lastTop = 0;
  $effect(() => {
    const seqs = slots.map((s) => s.seq);
    app.visible = seqs;
    untrack(() => {
      // While flying past, only the blank shapes are drawn.
      const fast = Math.abs(top - lastTop) > view * 1.5;
      lastTop = top;
      clearTimeout(wait);
      if (fast) wait = window.setTimeout(() => app.want(seqs), 45);
      else app.want(seqs);
    });
  });

  function scrolled() {
    top = box.scrollTop;
    if (top <= 40) unseen = 0;
    remember();
  }

  function wheel(e: WheelEvent) {
    if (!e.ctrlKey && !e.metaKey) return;
    e.preventDefault();
    if (Math.abs(e.deltaY) < 8) return;
    app.setSize(app.size - Math.sign(e.deltaY));
  }

  onMount(() => {
    const measure = () => {
      // Computed, because clientWidth includes the padding.
      const s = getComputedStyle(box);
      width = box.clientWidth - parseFloat(s.paddingLeft) - parseFloat(s.paddingRight);
      view = box.clientHeight;
    };
    measure(); // now, so that the view change has something to show
    const ro = new ResizeObserver(measure);
    ro.observe(box);
    box.addEventListener('wheel', wheel, { passive: false });
    return () => ro.disconnect();
  });

  function toTop() {
    unseen = 0;
    box.scrollTo({ top: 0, behavior: 'smooth' });
  }
</script>

<div class="wrap">
  <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
  <div class="box" bind:this={box} onscroll={scrolled} tabindex="0" role="region" aria-label={G ? 'Branches' : 'Timeline'}>
    <div class={["space", { moving }]} style:height="{L.height + 80}px">
      {#each days as d (d.date)}
        <h2 style:transform="translate({side + d.x}px, {d.y}px)" style:width="{d.w}px">
          {dayLabel(d.date)} <span>{d.count}</span>
        </h2>
      {/each}
      {#if G && slots.length}
        <Lanes {L} {G} {gap} from={slots[0].i} to={slots[slots.length - 1].i + 1} y0={stretch} y1={stretch + 1000 + view + 2 * OVER} />
      {/if}
      {#each slots as { i, seq } (seq)}
        {const item = $derived(app.items.get(seq))}
        <div class={["slot", { fresh: app.fresh.has(seq) }]} style:transform="translate({side + L.x[i]}px, {L.y[i]}px)" style:width="{L.w[i]}px" style:height="{L.h[i]}px">
          {#if item && G}
            {const lane = $derived(G.lanes[app.index.l![i]])}
            <Row {item} h={L.h[i]} {lane} tip={app.by === 'branch' && lane.newest === i} fly />
          {:else if item}<Tile {item} w={L.w[i]} h={L.h[i]} />{:else if !G}<div class="blank"></div>{/if}
        </div>
      {/each}
    </div>
  </div>
  {#if L.height > view && view}
    <Scrubber {L} {top} {view} onmove={(y) => (box.scrollTop = y)} />
  {/if}
  {#if unseen}
    <button class="new" onclick={toTop}>{unseen} new {unseen === 1 ? 'entry' : 'entries'} ↑</button>
  {/if}
</div>

<style>
  .wrap { position: relative; flex: 1; min-height: 0; }
  .box { position: absolute; inset: 0; overflow: hidden auto; padding: 0 76px 0 24px; scrollbar-width: none; overflow-anchor: none; outline: none; }
  .box::-webkit-scrollbar { display: none; }
  .space { position: relative; }
  h2 { position: absolute; margin: 0; height: 46px; padding: 14px 0 0 1px; font-size: 16px; line-height: 22px; font-weight: 600; letter-spacing: -0.01em; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  h2 span { color: var(--faint); font-weight: 500; font-size: 13px; margin-left: 4px; font-variant-numeric: tabular-nums; }
  .slot { position: absolute; }
  .blank { width: 100%; height: 100%; border-radius: 6px; background: var(--card); }
  .moving .slot { transition: transform 0.36s cubic-bezier(0.2, 0.8, 0.2, 1), width 0.36s cubic-bezier(0.2, 0.8, 0.2, 1), height 0.36s cubic-bezier(0.2, 0.8, 0.2, 1); }
  .moving h2 { transition: transform 0.36s cubic-bezier(0.2, 0.8, 0.2, 1); }
  .fresh > :global(*) { animation: arrive 0.5s cubic-bezier(0.2, 0.8, 0.2, 1); }
  @keyframes arrive { from { opacity: 0; transform: scale(0.86); } }
  .new { position: absolute; top: 10px; left: 50%; translate: -50%; padding: 8px 16px; border-radius: 20px; background: var(--accent); color: #160904; font-weight: 600; box-shadow: var(--shade); }
  @media (max-width: 560px) { .box { padding: 0 30px 0 10px; } }
</style>
