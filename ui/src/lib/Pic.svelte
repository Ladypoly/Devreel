<script lang="ts">
  import { app, thumb, thumbFor } from './app.svelte';
  import { blur } from './format';
  import type { Item } from './types';

  /** `hero`: may become the lightbox. `fly`: glides along when the view changes. Names must be unique on the page. */
  let { item, w, h, playing = false, hero = true, fly = false }: { item: Item; w: number; h: number; playing?: boolean; hero?: boolean; fly?: boolean } = $props();

  const m = $derived(item.m!);
  const src = $derived.by(() => {
    if (m.mime === 'image/svg+xml') return `/media/${app.project}/${m.hash}`;
    return m.state === 1 ? thumbFor(m, Math.max(w, h) * devicePixelRatio) : '';
  });
  const name = $derived(hero && app.hero === item.seq && !app.open ? 'hero' : fly && app.fly.has(item.seq) ? `fly-${item.seq}` : null);
  let shown = $state('');
</script>

<div class="pic" style:background-image={blur(m)} style:view-transition-name={name}>
  {#if src}
    <img {src} alt="" draggable="false" decoding="async" class={{ ready: shown === src }} onload={() => (shown = src)} />
  {:else}
    <span>{m.state === 2 ? 'No preview' : 'Making preview'}</span>
  {/if}
  {#if playing}
    <!-- svelte-ignore a11y_media_has_caption -->
    <video src={thumb(m.hash, 'hover.mp4')} autoplay muted loop playsinline></video>
  {/if}
</div>

<style>
  .pic { position: absolute; inset: 0; background: var(--card) center / 100% 100%; view-transition-class: fly; overflow: hidden; }
  img, video { position: absolute; inset: 0; width: 100%; height: 100%; object-fit: cover; }
  img { opacity: 0; transition: opacity 0.22s; }
  img.ready { opacity: 1; }
  span { position: absolute; inset: 0; display: grid; place-items: center; text-align: center; color: var(--soft); font-size: 12px; }
</style>
