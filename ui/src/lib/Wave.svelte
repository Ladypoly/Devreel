<script lang="ts">
  import { thumb } from './app.svelte';

  let { hash, at = 0, bars = 60, onseek }: { hash: string; at?: number; bars?: number; onseek?: (f: number) => void } = $props();
  let peaks = $state.raw<number[]>([]);

  $effect(() => {
    let live = true;
    fetch(thumb(hash, 'peaks.json')).then((r) => (r.ok ? r.json() : [])).then((p) => live && (peaks = p), () => {});
    return () => (live = false);
  });

  const heights = $derived.by(() => {
    if (!peaks.length) return Array<number>(bars).fill(0.04);
    const top = Math.max(24, ...peaks); // quiet recordings still fill the height, silence does not
    return Array.from({ length: bars }, (_, i) => {
      const from = Math.floor((i * peaks.length) / bars);
      const to = Math.max(from + 1, Math.floor(((i + 1) * peaks.length) / bars));
      return Math.max(0.04, Math.max(...peaks.slice(from, to)) / top);
    });
  });
  const path = $derived(heights.map((h, i) => `M${i + 0.5} ${50 - h * 48}V${50 + h * 48}`).join(''));
  const seek = (e: PointerEvent) => {
    const b = (e.currentTarget as Element).getBoundingClientRect();
    onseek?.(Math.min(1, Math.max(0, (e.clientX - b.left) / b.width)));
  };
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<svg viewBox="0 0 {bars} 100" preserveAspectRatio="none" class={{ seek: onseek }} onpointerdown={seek} onpointermove={(e) => e.buttons && seek(e)}>
  <path d={path} class="rest" />
  {#if at > 0}<path d={path} class="done" style:clip-path="inset(0 {100 - at * 100}% 0 0)" />{/if}
</svg>

<style>
  svg { width: 100%; height: 100%; display: block; }
  .seek { cursor: pointer; touch-action: none; }
  path { fill: none; stroke-width: 0.56; stroke-linecap: butt; }
  .rest { stroke: color-mix(in oklab, var(--text) 38%, transparent); }
  .done { stroke: var(--accent); }
</style>
