<script lang="ts">
  import { isNative, original, sharpFor, thumb } from './app.svelte';
  import { blur } from './format';
  import type { Asset } from './types';

  let { m, w, h, alt, hero }: { m: Asset; w: number; h: number; alt: string; hero: boolean } = $props();

  const long = $derived(Math.max(m.w ?? 0, m.h ?? 0));
  const svg = $derived(m.mime === 'image/svg+xml');
  const native = $derived(isNative(m));
  const sharp = $derived(sharpFor(m));

  let scale = $state(1);
  let x = $state(0);
  let y = $state(0);
  let drag = $state(false);
  let ready = $state('');
  const max = $derived(Math.max(4, ((m.w ?? w) / w) * 4));

  $effect(() => {
    void m.hash;
    scale = 1;
    x = y = 0;
  });

  function zoom(to: number, cx: number, cy: number) {
    const s = Math.min(max, Math.max(1, to));
    x = s === 1 ? 0 : cx - ((cx - x) * s) / scale;
    y = s === 1 ? 0 : cy - ((cy - y) * s) / scale;
    scale = s;
    hold();
  }
  function hold() {
    const lx = (w * (scale - 1)) / 2;
    const ly = (h * (scale - 1)) / 2;
    x = Math.min(lx, Math.max(-lx, x));
    y = Math.min(ly, Math.max(-ly, y));
  }
  const from = (e: MouseEvent) => {
    const b = (e.currentTarget as Element).getBoundingClientRect();
    return [e.clientX - b.left - b.width / 2, e.clientY - b.top - b.height / 2] as const;
  };
  function wheel(node: HTMLElement) {
    const f = (e: WheelEvent) => {
      e.preventDefault();
      zoom(scale * Math.exp(-e.deltaY * 0.0018), ...from(e));
    };
    node.addEventListener('wheel', f, { passive: false });
    return () => node.removeEventListener('wheel', f);
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class={["frame", { zoomed: scale > 1, drag }]}
  style:width="{w}px"
  style:height="{h}px"
  style:view-transition-name={hero ? 'hero' : null}
  {@attach wheel}
  ondblclick={(e) => (scale > 1 ? zoom(1, 0, 0) : zoom(Math.max(2, (m.w ?? w) / w / devicePixelRatio), ...from(e)))}
  onpointerdown={(e) => { if (scale > 1) { drag = true; (e.currentTarget as Element).setPointerCapture(e.pointerId); } }}
  onpointermove={(e) => { if (drag) { x += e.movementX; y += e.movementY; hold(); } }}
  onpointerup={() => (drag = false)}
  onpointercancel={() => (drag = false)}
>
  <div class="move" style:transform="translate({x}px, {y}px) scale({scale})" style:background-image={ready === sharp ? '' : blur(m)}>
    {#if m.state === 1 && !svg && ready !== sharp}<img src={thumb(m.hash, long > 256 ? '512.webp' : '256.webp')} alt="" draggable="false" />{/if}
    <img src={sharp} {alt} class={{ wait: ready !== sharp }} onload={() => (ready = sharp)} draggable="false" style:image-rendering={scale * w > 3 * (m.w ?? w) ? 'pixelated' : 'auto'} />
    {#if scale > 1.2 && native && long > 1600}<img src={original(m.hash)} alt="" draggable="false" />{/if}
  </div>
</div>

<style>
  .frame { overflow: hidden; border-radius: 6px; touch-action: none; cursor: zoom-in; }
  .zoomed { cursor: grab; }
  .drag { cursor: grabbing; }
  .move { position: relative; width: 100%; height: 100%; background-size: 100% 100%; }
  img { position: absolute; inset: 0; width: 100%; height: 100%; user-select: none; }
  .wait { opacity: 0; }
</style>
