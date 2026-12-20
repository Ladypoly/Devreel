<script lang="ts">
  import { original, thumb } from './app.svelte';
  import { blur, duration } from './format';
  import type { Asset } from './types';

  let { m, w, h, hero }: { m: Asset; w: number; h: number; hero: boolean } = $props();
  let el = $state<HTMLVideoElement>();
  let at = $state(0);
  let broken = $state(false);

  const sprite = $derived(m.meta?.sprite);
  const rows = $derived(sprite ? Math.ceil(sprite.n / sprite.cols) : 1);
  const len = $derived((m.ms ?? 0) / 1000);
  /** Every frame of the sheet, or 16 spread over it. */
  const frames = $derived.by(() => {
    if (!sprite) return [];
    const n = Math.min(16, sprite.n);
    return Array.from({ length: n }, (_, i) => Math.floor((i * sprite.n) / n));
  });
  const current = $derived(sprite ? frames.findLastIndex((f) => at >= (f / sprite.n) * len - 0.05) : -1);
  const long = $derived(Math.max(m.w ?? 0, m.h ?? 0));
  const poster = $derived(thumb(m.hash, long > 512 ? '1600.webp' : long > 256 ? '512.webp' : '256.webp'));

  $effect(() => {
    void m.hash;
    broken = false;
    at = 0;
  });

  function seek(f: number) {
    if (!el || !sprite) return;
    el.currentTime = (f / sprite.n) * len;
    el.play();
  }
</script>

<div style:width="{w}px">
  <div class="frame" style:height="{h}px" style:background-image={blur(m)} style:view-transition-name={hero ? 'hero' : null}>
    {#if broken}
      {#if m.state === 1}<img src={poster} alt="" />{/if}
      <p>Your browser cannot play this video format. <a href={original(m.hash)} download>Save the file</a></p>
    {:else}
      <!-- svelte-ignore a11y_media_has_caption -->
      <video
        bind:this={el}
        src={original(m.hash)}
        poster={m.state === 1 ? poster : ''}
        controls
        autoplay
        playsinline
        loop={len > 0 && len <= 15}
        ontimeupdate={() => (at = el?.currentTime ?? 0)}
        onerror={() => (broken = true)}
      ></video>
    {/if}
  </div>
  {#if sprite && !broken}
    <div class="strip">
      {#each frames as f, i (f)}
        <button class={{ on: i === current }} onclick={() => seek(f)} aria-label="Jump to {duration((f / sprite.n) * len * 1000)}">
          <i
            style:aspect-ratio="{sprite.tw} / {sprite.th}"
            style:background-image="url({thumb(m.hash, 'sprite.webp')})"
            style:background-size="{sprite.cols * 100}% {rows * 100}%"
            style:background-position="{((f % sprite.cols) / (sprite.cols - 1)) * 100}% {rows > 1 ? (Math.floor(f / sprite.cols) / (rows - 1)) * 100 : 0}%"
          ></i>
        </button>
      {/each}
    </div>
  {/if}
</div>

<style>
  .frame { position: relative; background-size: 100% 100%; border-radius: 6px; overflow: hidden; }
  video, img { width: 100%; height: 100%; display: block; }
  p { position: absolute; inset: auto 0 0; margin: 0; padding: 14px; background: #000c; color: #fff; text-align: center; }
  p a { text-decoration: underline; }
  .strip { display: flex; gap: 2px; margin-top: 8px; height: 46px; border-radius: 6px; overflow: hidden; }
  /* The button crops, the frame inside keeps its shape. */
  .strip button { flex: 1 1 0; min-width: 0; height: 100%; overflow: hidden; display: grid; place-items: center; opacity: 0.5; transition: opacity 0.15s; }
  .strip i { min-width: 100%; min-height: 100%; }
  .strip button:hover, .strip .on { opacity: 1; }
</style>
