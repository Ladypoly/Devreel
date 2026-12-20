<script lang="ts">
  import { original } from './app.svelte';
  import { duration } from './format';
  import Icon from './Icon.svelte';
  import type { Asset } from './types';
  import Wave from './Wave.svelte';

  let { m }: { m: Asset } = $props();
  let el = $state<HTMLAudioElement>();
  let at = $state(0);
  let paused = $state(true);
  const len = $derived((m.ms ?? 0) / 1000);
</script>

<div class="audio">
  <div class="wave"><Wave hash={m.hash} bars={150} at={len ? at / len : 0} onseek={(f) => { if (el) el.currentTime = f * len; }} /></div>
  <div class="bar">
    <button class="play" onclick={() => (paused ? el?.play() : el?.pause())} aria-label={paused ? 'Play' : 'Pause'}>
      <Icon d={paused ? 'M8 5l11 7-11 7V5z' : 'M8 5v14M16 5v14'} size={24} width={2.4} />
    </button>
    <span>{duration(at * 1000)} / {duration(m.ms ?? 0)}</span>
  </div>
  <audio bind:this={el} bind:paused src={original(m.hash)} autoplay ontimeupdate={() => (at = el?.currentTime ?? 0)}></audio>
</div>

<style>
  .audio { width: min(900px, 100%); }
  .wave { height: min(220px, 34vh); }
  .bar { display: flex; align-items: center; gap: 14px; margin-top: 18px; color: var(--soft); font-variant-numeric: tabular-nums; }
  .play { width: 52px; height: 52px; border-radius: 50%; background: var(--accent); color: #160904; display: grid; place-items: center; }
</style>
