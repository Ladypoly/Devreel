<script lang="ts">
  import { fade } from 'svelte/transition';
  import { app, sharpFor, thumb } from './app.svelte';
  import { blur, dayShort } from './format';
  import Icon from './Icon.svelte';
  import type { Entry, Item } from './types';

  let { e }: { e: Entry } = $props();

  const MODES = [['slide', 'Slide'], ['fade', 'Fade'], ['diff', 'Difference']] as const;
  let mode = $state<'slide' | 'fade' | 'diff'>('slide');
  let list = $state.raw<Item[]>([]);
  let at = $state(50);
  let side = $state<'left' | 'right'>('left');
  let playing = $state(-1); // version shown while playing; -1 = not playing
  let w = $state(0);
  let h = $state(0);

  $effect(() => {
    void app.index; // a new version may have come in
    const id = e.id;
    app.versions(e.subject!).then((l) => {
      list = l;
      if (app.vs === null || id !== app.open?.id) return; // closed meanwhile
      if (app.vs !== id && l.some((v) => v.id === app.vs)) return;
      const i = l.findIndex((v) => v.id === id);
      app.setVs((l[i - 1] ?? l[i + 1])?.id ?? '');
    });
  });

  const right = $derived(list.find((v) => v.id === e.id));
  const left = $derived(list.find((v) => v.id === app.vs));
  const shape = $derived((right?.m?.w || 16) / (right?.m?.h || 9));
  const box = $derived({ w: Math.min(w, h * shape), h: Math.min(h, w / shape) });
  const now = $derived(playing >= 0 ? list[playing] : null);

  function choose(v: Item) {
    playing = -1;
    if (v.id === e.id) side = 'right';
    else if (v.id === app.vs) side = 'left';
    else if (side === 'left') app.setVs(v.id);
    else app.show(v.id, 'step', true);
  }
  $effect(() => {
    if (playing < 0) return;
    const next = (playing + 1) % list.length;
    new Image().src = sharpFor(list[next].m!);
    const t = setTimeout(() => (playing = next), next ? 1100 : 2200);
    return () => clearTimeout(t);
  });
</script>

<div class="stage">
  <div class="fit" bind:clientWidth={w} bind:clientHeight={h}>
    {#if left && right && w}
      <div class={['two', mode, { playing: now }]} style:width="{box.w}px" style:height="{box.h}px" style:--at="{at}%">
        {#if now}
          {#key now.seq}<img src={sharpFor(now.m!)} alt={now.title} in:fade={{ duration: 420 }} out:fade={{ duration: 200, delay: 420 }} />{/key}
          <span class="date left">{dayShort(now.ts)}</span>
        {:else}
          <img src={sharpFor(left.m!)} alt={left.title} style:background-image={blur(left.m!)} />
          <img class="top" src={sharpFor(right.m!)} alt={right.title} />
          {#if mode === 'slide'}<i></i>{/if}
          {#if mode !== 'diff'}
            <input {@attach (n) => n.focus()} type="range" min="0" max="100" step="0.1" bind:value={at} aria-label="{left.title} to {right.title}" />
          {/if}
          <button class={['date', 'left', { on: side === 'left' }]} onclick={() => (side = 'left')} aria-pressed={side === 'left'} title="Choose the left picture below">{dayShort(left.ts)}</button>
          <button class={['date', 'right', { on: side === 'right' }]} onclick={() => (side = 'right')} aria-pressed={side === 'right'} title="Choose the right picture below">{dayShort(right.ts)}</button>
        {/if}
      </div>
    {:else if list.length === 1}
      <p>There is only one picture of this yet.</p>
    {/if}
  </div>
</div>
<div class="bar">
  <div class="modes" role="group" aria-label="Compare by">
    {#each MODES as [id, name] (id)}<button aria-pressed={mode === id && !now} onclick={() => { mode = id; playing = -1; }}>{name}</button>{/each}
  </div>
  <div class="versions" role="group" aria-label="Versions">
    {#each list as v (v.id)}
      <button
        class={{ on: now ? v.seq === now.seq : v.id === app.vs || v.id === e.id }}
        onclick={() => choose(v)}
        title="{v.title}, {dayShort(v.ts)}"
        aria-label="{v.title}, {dayShort(v.ts)}"
        style:background-image={v.m?.blur ? `url(${thumb(v.m.hash, '256.webp')}), ${blur(v.m)}` : ''}
      ></button>
    {/each}
  </div>
  <button class="round" disabled={list.length < 2} onclick={() => (playing = now ? -1 : 0)} aria-label={now ? 'Stop' : 'Play all versions'} title={now ? 'Stop' : 'Play all versions'}>
    <Icon d={now ? 'M7 7h10v10H7z' : 'M7 4.5v15l12-7.5z'} />
  </button>
</div>

<style>
  .stage { position: relative; flex: 1; min-height: 0; }
  .fit { position: absolute; inset: 0 24px; display: grid; place-items: center; }
  .two { position: relative; overflow: hidden; border-radius: 6px; background: var(--card); isolation: isolate; user-select: none; }
  img { position: absolute; inset: 0; width: 100%; height: 100%; object-fit: contain; background: center / 100% 100% no-repeat; }
  .slide .top { clip-path: inset(0 0 0 var(--at)); }
  .fade .top { opacity: var(--at); }
  .diff:not(.playing) { background: #000; filter: brightness(2); }
  .diff .top { mix-blend-mode: difference; }
  i { position: absolute; inset: 0 auto 0 var(--at); width: 2px; margin-left: -1px; background: #fff; box-shadow: 0 0 0 1px #0004; pointer-events: none; }
  /* The thumb's centre runs from edge to edge, so it stays on the line. */
  input { position: absolute; inset: 0 -18px; width: calc(100% + 36px); height: 100%; margin: 0; appearance: none; background: none; cursor: ew-resize; outline: none; }
  input::-webkit-slider-thumb { appearance: none; width: 36px; height: 36px; border-radius: 50%; background: #fff; box-shadow: 0 2px 12px #0007; }
  input::-moz-range-thumb { width: 36px; height: 36px; border: 0; border-radius: 50%; background: #fff; box-shadow: 0 2px 12px #0007; }
  input:focus-visible::-webkit-slider-thumb { box-shadow: 0 0 0 3px var(--accent), 0 2px 12px #0007; }
  input:focus-visible::-moz-range-thumb { box-shadow: 0 0 0 3px var(--accent), 0 2px 12px #0007; }
  .date { position: absolute; bottom: 12px; height: 28px; line-height: 28px; padding: 0 12px; border-radius: 14px; background: #0b0e0fc9; color: #ffffffd0; font-size: 13px; font-weight: 600; }
  .date.left { left: 12px; } .date.right { right: 12px; }
  .date.on { color: #14191a; background: #fff; }
  .bar { display: flex; align-items: center; gap: 14px; height: 78px; padding: 0 24px; }
  .modes { display: flex; flex: none; padding: 2px; border-radius: 17px; background: var(--card); }
  .modes button { height: 30px; padding: 0 13px; border-radius: 15px; color: var(--soft); font-weight: 550; }
  .modes button[aria-pressed='true'] { background: var(--text); color: var(--bg); }
  .versions { display: flex; gap: 8px; flex: 1; min-width: 0; overflow-x: auto; padding: 8px 5px; scrollbar-width: none; justify-content: safe center; }
  .versions button { width: 76px; height: 48px; flex: none; border-radius: 6px; background: var(--card) center / cover; opacity: 0.55; }
  .versions button:hover, .versions .on { opacity: 1; }
  .versions .on { box-shadow: 0 0 0 2px var(--bg), 0 0 0 4px var(--text); }
  .round:disabled { opacity: 0.35; }
  @media (max-width: 700px) {
    .bar { height: auto; padding: 8px 12px; flex-wrap: wrap; gap: 4px 10px; }
    .versions { order: 3; flex-basis: 100%; }
    .modes { margin-right: auto; }
    .fit { inset: 0 8px; }
  }
</style>
