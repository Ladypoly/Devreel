<script lang="ts">
  import { app } from './app.svelte';
  import { dateOf, dayLabel, monthName } from './format';
  import { dayAt, type Layout } from './layout';

  let { L, top, view, onmove }: { L: Layout; top: number; view: number; onmove: (y: number) => void } = $props();

  const PAD = 14;
  let rail: HTMLDivElement;
  let hover = $state<number | null>(null);
  let drag = $state(false);

  const room = $derived(view - 2 * PAD);
  const max = $derived(Math.max(1, L.height + 80 - view));
  const at = (y: number) => PAD + (Math.min(y, max) / max) * room;

  /** Year, else month, else day names, as many as fit. */
  const labels = $derived.by(() => {
    const all = L.days.map((d, i) => {
      const t = dateOf(d.date);
      const older = L.days[i - 1] && dateOf(L.days[i - 1].date);
      const year = !older || older.getFullYear() !== t.getFullYear();
      const month = year || older.getMonth() !== t.getMonth();
      return { y: at(d.y), rank: year ? 0 : month ? 1 : 2, text: year && i ? String(t.getFullYear()) : month ? monthName.format(t) : String(t.getDate()) };
    });
    const out: typeof all = [];
    for (const rank of [0, 1, 2]) {
      for (const l of all) if (l.rank === rank && out.every((o) => Math.abs(o.y - l.y) > 19)) out.push(l);
      if (out.length > 40) break;
    }
    return out;
  });

  const flags = $derived.by(() => {
    const out: { y: number; release: boolean }[] = [];
    let last = -9;
    for (let i = 0; i < app.index.k.length; i++) {
      const k = app.index.k[i];
      if (k !== 'm' && k !== 'r') continue;
      const y = at(L.y[i]);
      if (y - last >= 4) out.push({ y: (last = y), release: k === 'r' });
    }
    return out;
  });

  const toY = (clientY: number) => {
    const f = (clientY - rail.getBoundingClientRect().top - PAD) / room;
    return Math.min(1, Math.max(0, f)) * max;
  };
  const shown = $derived(drag ? top : hover);
  const label = $derived(L.days[dayAt(L, (shown ?? top) + 60)]?.date ?? '');

  function key(e: KeyboardEvent) {
    const i = dayAt(L, top);
    const to =
      e.key === 'ArrowDown' ? L.days[i + 1]?.y
      : e.key === 'ArrowUp' ? (L.days[i].y < top - 1 ? L.days[i].y : L.days[i - 1]?.y)
      : e.key === 'Home' ? 0
      : e.key === 'End' ? max
      : undefined;
    if (to === undefined) return;
    e.preventDefault();
    onmove(to);
  }
</script>

<div
  class={["rail", { drag }]}
  bind:this={rail}
  role="slider"
  tabindex="0"
  aria-label="Jump to date"
  aria-orientation="vertical"
  aria-valuemin="0"
  aria-valuemax="100"
  aria-valuenow={Math.round((top / max) * 100)}
  aria-valuetext={label && dayLabel(label)}
  onkeydown={key}
  onpointerdown={(e) => { drag = true; rail.setPointerCapture(e.pointerId); onmove(toY(e.clientY)); }}
  onpointermove={(e) => { hover = toY(e.clientY); if (drag) onmove(hover); }}
  onpointerup={() => (drag = false)}
  onpointercancel={() => (drag = false)}
  onpointerleave={() => (hover = null)}
>
  {#each labels as l (l.y)}<span class="rank{l.rank}" style:top="{l.y}px">{l.text}</span>{/each}
  {#each flags as f (f.y)}<i class={{ release: f.release }} style:top="{f.y}px"></i>{/each}
  <div class="now" style:top="{at(top)}px"></div>
  {#if shown !== null && label}
    <div class="bubble" style:top="{Math.min(view - 20, Math.max(20, at(shown)))}px">{dayLabel(label)}</div>
  {/if}
</div>

<style>
  .rail { position: absolute; inset: 0 0 0 auto; width: 64px; cursor: ns-resize; touch-action: none; user-select: none; outline-offset: -3px; }
  span { position: absolute; right: 17px; translate: 0 -50%; font-size: 11.5px; color: var(--faint); font-variant-numeric: tabular-nums; }
  .rank0 { font-weight: 650; color: var(--text); }
  .rank1 { font-weight: 550; color: var(--soft); }
  i { position: absolute; left: 12px; width: 6px; height: 6px; margin-top: -3px; border-radius: 50%; background: var(--milestone); }
  i.release { background: var(--release); }
  .now { position: absolute; right: 0; width: 8px; height: 22px; margin-top: -11px; background: var(--accent); border-radius: 4px 0 0 4px; }
  .bubble { position: absolute; right: 58px; translate: 0 -50%; padding: 6px 13px; border-radius: 17px; background: var(--text); color: var(--bg); font-weight: 600; font-size: 13px; white-space: nowrap; pointer-events: none; box-shadow: var(--shade); }
  @media (max-width: 560px) { .rail { width: 26px; } span { display: none; } i { left: 6px; } .now { width: 6px; } .bubble { right: 30px; } }
</style>
