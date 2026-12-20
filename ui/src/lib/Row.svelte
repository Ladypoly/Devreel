<script lang="ts">
  import { app } from './app.svelte';
  import Agent from './Agent.svelte';
  import Icon from './Icon.svelte';
  import Pic from './Pic.svelte';
  import Wave from './Wave.svelte';
  import { KIND_ICON, duration, plain, time } from './format';
  import type { Lane } from './graph';
  import type { Item } from './types';

  let { item, h, lane, tip, fly }: { item: Item; h: number; lane: Lane; tip: boolean; fly: boolean } = $props();

  const m = $derived(item.m);
  const type = $derived(m?.mime.split('/')[0] ?? 'text');
  const visual = $derived(type === 'image' || type === 'video');
  const ph = $derived(h - 12);
  const pw = $derived(Math.round(ph * Math.min(2.2, Math.max(0.6, (m?.w || 16) / (m?.h || 9)))));
  let playing = $state(false);

  const click = (e: MouseEvent) => {
    if (e.ctrlKey || e.metaKey || e.shiftKey || e.button) return;
    e.preventDefault();
    app.show(item.id);
  };
</script>

<a
  href="?p={app.project}&e={item.id}"
  class={['row', item.kind]}
  aria-label="{item.kind}: {item.title}, {item.agent}, {lane.name}"
  onclick={click}
  onpointerenter={(e) => (playing = type === 'video' && m?.state === 1 && e.pointerType === 'mouse')}
  onpointerleave={() => (playing = false)}
  draggable="false"
>
  {#if visual}
    <span class="thumb" style:width="{pw}px" style:height="{ph}px">
      <Pic {item} w={pw} h={ph} {playing} {fly} />
      {#if type === 'video' && m?.ms}<em>{duration(m.ms)}</em>{:else if item.n > 1}<em>+{item.n - 1}</em>{/if}
    </span>
  {:else if type === 'audio' && m}
    <span class="wave"><Wave hash={m.hash} bars={40} /></span>
  {/if}
  <span class="text">
    <span class="title">
      {#if tip}<span class="tip"><i style:background={lane.color}></i>{lane.name || 'No branch'}</span>{/if}
      {#if item.kind !== 'note' && item.kind !== 'commit'}<span class="kind"><Icon d={KIND_ICON[item.kind]} size={15} width={2.1} /></span>{/if}
      <b>{item.title}</b>
    </span>
    {#if h > 96 && item.text}<span class="more">{plain(item.text)}</span>{/if}
    <span class="meta">
      <Agent name={item.agent} />
      <span>{time(item.ts)}</span>
      {#if item.kind === 'commit' && item.commit}<span class="mono">{item.commit.slice(0, 7)}</span>{/if}
      {#if app.by === 'branch' && !tip}<span class="branch"><i style:background={lane.color}></i>{lane.name || 'No branch'}</span>{/if}
    </span>
  </span>
</a>

<style>
  .row { display: flex; align-items: center; gap: 16px; width: 100%; height: 100%; padding: 0 12px 0 8px; border-radius: 10px; user-select: none; contain: strict; }
  .row:hover { background: var(--card); }
  .row:focus-visible { outline-offset: -2px; }
  .thumb { position: relative; flex: none; border-radius: 6px; overflow: hidden; }
  .thumb em { position: absolute; right: 5px; top: 5px; padding: 1px 6px; border-radius: 9px; background: #0b0e0fb5; color: #fff; font: 600 11px/16px 'Instrument Sans Variable', sans-serif; font-variant-numeric: tabular-nums; }
  .wave { width: 150px; height: 34px; flex: none; }
  .text { display: flex; flex-direction: column; justify-content: center; gap: 3px; min-width: 0; flex: 1; }
  .title { display: flex; align-items: center; gap: 7px; min-width: 0; }
  b { font-size: 15px; font-weight: 600; line-height: 1.3; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .commit b { font-size: 13.5px; font-weight: 450; color: var(--soft); }
  .more { max-width: 78ch; color: var(--soft); font-size: 13px; line-height: 1.4; display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 2; line-clamp: 2; overflow: hidden; }
  .meta { display: flex; align-items: center; gap: 12px; font-size: 12px; color: var(--faint); white-space: nowrap; min-width: 0; }
  .kind { display: grid; color: var(--k); flex: none; }
  .tip, .branch { display: inline-flex; align-items: center; gap: 6px; min-width: 0; }
  .tip { flex: none; max-width: 240px; height: 23px; padding: 0 10px; border-radius: 12px; background: var(--card-up); font-size: 12.5px; font-weight: 600; }
  .tip i, .branch i { width: 8px; height: 8px; border-radius: 50%; flex: none; }
  /* One line is enough for a commit. */
  .commit .text { flex-direction: row; justify-content: flex-start; align-items: center; gap: 14px; }
  .commit .title { flex: 0 1 auto; }
  .commit .meta { flex: none; }
  .milestone { --k: var(--milestone); } .release { --k: var(--release); } .decision { --k: var(--decision); } .bug { --k: var(--bug); } .fix { --k: var(--fix); }
  @media (max-width: 560px) { .row { gap: 10px; } .branch, .wave { display: none; } .commit .meta > :not(:first-child) { display: none; } }
</style>
