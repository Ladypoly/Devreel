<script lang="ts">
  import { app } from './app.svelte';
  import Agent from './Agent.svelte';
  import Icon from './Icon.svelte';
  import Pic from './Pic.svelte';
  import Wave from './Wave.svelte';
  import { KIND_ICON, duration, plain, time } from './format';
  import type { Item } from './types';

  let { item, w, h }: { item: Item; w: number; h: number } = $props();

  const m = $derived(item.m);
  const type = $derived(m?.mime.split('/')[0] ?? 'text');
  const visual = $derived(type === 'image' || type === 'video');
  const marked = $derived(item.kind === 'milestone' || item.kind === 'release');
  const small = $derived(h < 135);
  const line = $derived(item.kind === 'commit' && !m && h < 135);
  let playing = $state(false);
  let timer = 0;
  const enter = (e: PointerEvent) => {
    // A moment's rest, so crossing the grid does not start ten videos.
    if (type === 'video' && m?.state === 1 && e.pointerType === 'mouse') timer = window.setTimeout(() => (playing = true), 140);
  };
  const leave = () => {
    clearTimeout(timer);
    playing = false;
  };
  $effect(() => () => clearTimeout(timer));

  const click = (e: MouseEvent) => {
    if (e.ctrlKey || e.metaKey || e.shiftKey || e.button) return; // new tab
    e.preventDefault();
    app.show(item.id);
  };
</script>

<a
  href="?p={app.project}&e={item.id}"
  class={["tile", item.kind, { small, line }]}
  aria-label="{item.kind}: {item.title}, {item.agent}"
  onclick={click}
  onpointerenter={enter}
  onpointerleave={leave}
  draggable="false"
>
  {#if visual && m}
    <Pic {item} {w} {h} {playing} fly />
    <div class="over">
      <b>{item.title}</b>
      {#if !small}<span><Agent name={item.agent} /> {time(item.ts)}</span>{/if}
    </div>
    <div class="marks">
      {#if marked}<span class="flag"><Icon d={KIND_ICON[item.kind]} size={13} width={2.2} /></span>{/if}
      <i></i>
      {#if type === 'video'}<span>{m.ms ? duration(m.ms) : 'video'}</span>{/if}
      {#if item.n > 1}<span>+{item.n - 1}</span>{/if}
    </div>
  {:else}
    <div class="card">
      <div class="top">
        <Icon d={KIND_ICON[item.kind]} size={15} width={2} />
        {#if item.kind === 'commit' && item.commit}<span class="mono">{item.commit.slice(0, 7)}</span>{:else}{item.kind}{/if}
        {#if type === 'audio' && m?.ms}<em>{duration(m.ms)}</em>{/if}
        {#if line}<em>{time(item.ts)}</em><Agent name={item.agent} label={false} />{/if}
      </div>
      {#if type === 'audio' && m && !small}<div class="wave"><Wave hash={m.hash} bars={44} /></div>{/if}
      <b>{item.title}</b>
      {#if item.text && type !== 'audio' && h > 170 && item.kind !== 'commit'}<p>{plain(item.text)}</p>{/if}
      {#if !small}<div class="foot"><Agent name={item.agent} /> {time(item.ts)}</div>{/if}
    </div>
  {/if}
</a>

<style>
  .tile { display: block; width: 100%; height: 100%; border-radius: 6px; overflow: hidden; position: relative; user-select: none; contain: strict; }
  .tile:focus-visible { outline-offset: -2px; }
  .over { position: absolute; inset: auto 0 0; padding: 34px 11px 9px; color: #fff; background: linear-gradient(transparent, #000000b8); opacity: 0; transition: opacity 0.15s; }
  .tile:hover .over, .tile:focus-visible .over { opacity: 1; }
  .over b { display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 2; line-clamp: 2; overflow: hidden; font-weight: 600; line-height: 1.3; }
  .over span { display: flex; gap: 8px; align-items: center; margin-top: 5px; font-size: 12px; color: #ffffffd0; }
  .small .over { padding: 20px 8px 6px; font-size: 12px; }
  .small .over b { -webkit-line-clamp: 1; line-clamp: 1; }

  .marks { position: absolute; inset: 7px 7px auto; display: flex; gap: 5px; pointer-events: none; }
  .marks i { flex: 1; }
  .marks span { height: 21px; padding: 0 7px; border-radius: 11px; background: #0b0e0fb5; color: #fff; font-size: 11.5px; font-weight: 600; font-variant-numeric: tabular-nums; display: grid; place-items: center; }
  .marks .flag { width: 21px; padding: 0; background: #ffb545; color: #1a1204; }
  .release .marks .flag { background: #c79bff; }

  .card { height: 100%; padding: 13px 14px 11px; background: var(--card); display: flex; flex-direction: column; gap: 7px; transition: background 0.15s; }
  .tile:hover .card { background: var(--card-up); }
  .top { display: flex; align-items: center; gap: 6px; font-size: 12px; font-weight: 600; color: var(--k); text-transform: capitalize; }
  .top em { margin-left: auto; font-style: normal; font-weight: 500; color: var(--soft); font-variant-numeric: tabular-nums; }
  .top .mono { text-transform: none; font-weight: 500; }
  .card b { font-size: 15.5px; line-height: 1.3; font-weight: 600; letter-spacing: -0.005em; overflow: hidden; display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 4; line-clamp: 4; flex: 0 1 auto; overflow-wrap: anywhere; }
  .card p { margin: 0; color: var(--soft); font-size: 13px; line-height: 1.4; overflow: hidden; flex: 1 1 0; min-height: 0; white-space: pre-line; mask: linear-gradient(#000 60%, transparent); }
  .foot { margin-top: auto; padding-top: 3px; display: flex; gap: 8px; align-items: center; font-size: 12px; color: var(--soft); }
  .wave { flex: 1 1 0; min-height: 20px; }
  .wave + b { -webkit-line-clamp: 2; line-clamp: 2; }
  .small .card { padding: 9px 11px; gap: 4px; }
  .small .card b { font-size: 13px; -webkit-line-clamp: 3; line-clamp: 3; }

  /* Commits are the background hum of a project: lighter than what people and agents wrote. */
  .commit .card { background: none; box-shadow: inset 0 0 0 1px var(--line); border-radius: 6px; }
  .commit .card b { font-size: 13.5px; font-weight: 500; }

  .line .card { padding: 7px 10px; gap: 1px; justify-content: center; }
  .line .card b { font-size: 13px; -webkit-line-clamp: 1; line-clamp: 1; }
  .line .top { font-size: 11.5px; }

  .milestone { --k: var(--milestone); } .release { --k: var(--release); } .decision { --k: var(--decision); }
  .bug { --k: var(--bug); } .fix { --k: var(--fix); } .commit { --k: var(--commit); } .note { --k: var(--note); }
</style>
