<script lang="ts">
  import { app } from './app.svelte';
  import { ago, blur } from './format';
  import Icon from './Icon.svelte';

  let open = $state(false);
  let root: HTMLDivElement;
  const now = $derived(app.projects.find((p) => p.id === app.project));
  const others = $derived(app.projects.some((p) => p.id !== app.project));
</script>

<svelte:window
  onpointerdown={(e) => { if (!root.contains(e.target as Node)) open = false; }}
  onkeydown={(e) => { if (e.key === 'Escape') open = false; }}
/>

<div class="pick" bind:this={root}>
  <button class="now" onclick={() => (open = !open)} aria-expanded={open} aria-label="Switch project, now {now?.name ?? 'none'}">
    <b>{now?.name ?? 'Devreel'}</b>
    {#if others}<Icon d="M7 10l5 5 5-5" size={18} />{/if}
  </button>
  {#if open && others}
    <ul>
      {#each app.projects as p (p.id)}
        <li>
          <button class={{ on: p.id === app.project }} onclick={() => { open = false; app.pick(p.id); }}>
            <span class="cover" style:background-image={p.cover ? `url(/thumb/${p.id}/${p.cover.hash}-256.webp), ${blur(p.cover)}` : ''}>{p.cover ? '' : p.name[0]?.toUpperCase()}</span>
            <span class="text"><b>{p.name}</b>{p.entries.toLocaleString('en')} {p.entries === 1 ? 'entry' : 'entries'}, {ago(p.last)}</span>
          </button>
        </li>
      {/each}
    </ul>
  {/if}
</div>

<style>
  .pick { position: relative; flex: none; }
  .now { display: flex; align-items: center; gap: 2px; height: 42px; padding: 0 8px; margin-left: -8px; border-radius: 10px; color: var(--soft); }
  .now:hover { background: var(--card); }
  .now b { font-size: 20px; font-weight: 650; letter-spacing: -0.02em; color: var(--text); max-width: 240px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  ul { position: absolute; z-index: 20; top: calc(100% + 6px); left: -8px; width: 320px; max-height: 70vh; overflow: auto; margin: 0; padding: 8px; list-style: none; border-radius: 18px; background: var(--card-up); box-shadow: var(--shade); }
  li button { display: flex; gap: 12px; align-items: center; width: 100%; padding: 8px; border-radius: 11px; text-align: left; }
  li button:hover, li .on { background: var(--card); }
  .cover { width: 72px; height: 44px; border-radius: 7px; background: var(--line) center / cover; display: grid; place-items: center; font-weight: 700; font-size: 18px; color: var(--soft); flex: none; }
  .text { display: grid; font-size: 12.5px; color: var(--soft); min-width: 0; }
  .text b { font-size: 14.5px; font-weight: 600; color: var(--text); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
</style>
