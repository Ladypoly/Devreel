<script lang="ts">
  import { onMount } from 'svelte';
  import { SIZES, app } from './lib/app.svelte';
  import Activity from './lib/Activity.svelte';
  import Grid from './lib/Grid.svelte';
  import Icon from './lib/Icon.svelte';
  import Lightbox from './lib/Lightbox.svelte';
  import Projects from './lib/Projects.svelte';
  import Replay from './lib/Replay.svelte';
  import Search from './lib/Search.svelte';
  import Tree from './lib/Tree.svelte';
  import type { ViewName } from './lib/types';

  onMount(() => void app.start());

  const name = $derived(app.projects.find((p) => p.id === app.project)?.name);
  $effect(() => {
    document.title = app.open ? app.open.title : name ? `${name} | Devreel` : 'Devreel';
  });

  const system = matchMedia('(prefers-color-scheme: light)');
  const isDark = () => (document.documentElement.dataset.theme ?? (system.matches ? 'light' : 'dark')) === 'dark';
  let dark = $state(isDark());
  system.addEventListener('change', () => (dark = isDark()));
  function theme() {
    localStorage.theme = document.documentElement.dataset.theme = dark ? 'light' : 'dark';
    dark = !dark;
  }
  const VIEWS: [ViewName, string, string][] = [
    ['timeline', 'Timeline', 'M4 5h7v6H4zM14 5h6v6h-6zM4 14h5v5H4zM12 14h8v5h-8z'],
    ['tree', 'Tree', 'M5 4v13a2 2 0 002 2h4M5 9h6M14 6.5h6v5h-6zM14 16h6v5h-6z'],
    ['branches', 'Branches', 'M6 3v18M6 15c0-5 11-3 11-8M17 7a2 2 0 100-4 2 2 0 000 4z'],
    ['activity', 'Activity', 'M4 4h4v4H4zM10 4h4v4h-4zM16 4h4v4h-4zM4 10h4v4H4zM10 10h4v4h-4zM16 10h4v4h-4zM4 16h4v4H4zM10 16h4v4h-4z'],
  ];
  const SUN = 'M12 8a4 4 0 100 8 4 4 0 000-8zM12 2.5v2M12 19.5v2M2.5 12h2M19.5 12h2M5.3 5.3l1.4 1.4M17.3 17.3l1.4 1.4M5.3 18.7l1.4-1.4M17.3 6.7l1.4-1.4';
  const MOON = 'M20 14.5A8.5 8.5 0 019.5 4a8.5 8.5 0 1010.5 10.5z';
</script>

<div class="page" inert={!!app.open || app.replay}>
  <header>
    <Projects />
    <Search />
    <div class="pick" role="group" aria-label="View">
      {#each VIEWS as [id, label, icon] (id)}
        <button aria-pressed={app.view === id} aria-label={label} onclick={() => app.setView(id)}><Icon d={icon} size={16} /><span>{label}</span></button>
      {/each}
    </div>
    <div class="tools">
      {#if app.status === 'offline'}<span class="off" role="status">Reconnecting</span>{/if}
      {#if app.view === 'branches'}
        <div class="pick by" role="group" aria-label="Lanes">
          <button aria-pressed={app.by === 'branch'} onclick={() => app.setView('branches', 'branch')}>By branch</button>
          <button aria-pressed={app.by === 'agent'} onclick={() => app.setView('branches', 'agent')}>By agent</button>
        </div>
      {/if}
      <button class="toggle" aria-pressed={!app.hideCommits} onclick={() => app.toggleCommits()}>Commits</button>
      {#if app.view !== 'activity'}
      <button class="round" disabled={app.size === 0} onclick={() => app.setSize(app.size - 1)} aria-label="Smaller tiles"><Icon d="M5 12h14" /></button>
      <button class="round" disabled={app.size === SIZES.length - 1} onclick={() => app.setSize(app.size + 1)} aria-label="Larger tiles"><Icon d="M5 12h14M12 5v14" /></button>
      {/if}
      <button class="round" disabled={!app.index.s.length} onclick={() => (app.replay = true)} aria-label="Replay" title="Replay"><Icon d="M7 4.5v15l12-7.5z" /></button>
      <a class="round" href={app.story} target="_blank" aria-label="Story page" title="Story page"><Icon d="M12 6.5c-2-1.7-5-2-8.5-2v14c3.5 0 6.5.3 8.5 2 2-1.7 5-2 8.5-2v-14c-3.5 0-6.5.3-8.5 2zM12 6.5v14" /></a>
      <button class="round" onclick={theme} aria-label={dark ? 'Light theme' : 'Dark theme'}><Icon d={dark ? SUN : MOON} /></button>
    </div>
  </header>

  {#if app.status !== 'loading' && !app.index.s.length}
    <div class="empty">
      {#if app.error}
        <h1>That filter does not work</h1>
        <p>{app.error}</p>
        <button onclick={() => app.clearFilters()}>Clear filters</button>
      {:else if app.filtered}
        <h1>Nothing matches</h1>
        <button onclick={() => app.clearFilters()}>Clear filters</button>
      {:else if app.status === 'offline'}
        <h1>Devreel is not running</h1>
        <p>This page reconnects by itself. Start it with <code>devreel open</code>.</p>
      {:else}
        <h1>No entries yet</h1>
        <p>Run this in a project folder. The entry appears here at once.</p>
        <code>devreel add "First playable" -k milestone -m screenshot.png</code>
      {/if}
    </div>
  {:else if app.view === 'tree'}
    <Tree />
  {:else if app.view === 'activity'}
    <Activity />
  {:else}
    <Grid />
  {/if}
</div>

{#if app.replay}<Replay />{/if}
{#if app.open}<Lightbox e={app.open} />{/if}

<style>
  .page { height: 100%; display: flex; flex-direction: column; }
  header { display: flex; align-items: center; gap: 22px; padding: 10px 14px 8px 24px; }
  .tools { display: flex; align-items: center; gap: 2px; margin-left: auto; }
  .pick { display: flex; flex: none; padding: 2px; border-radius: 18px; background: var(--card); }
  .pick button { display: flex; align-items: center; gap: 7px; height: 32px; padding: 0 13px; border-radius: 16px; font-weight: 550; color: var(--soft); white-space: nowrap; }
  .pick button:hover { color: var(--text); }
  .pick button[aria-pressed='true'] { background: var(--text); color: var(--bg); }
  .by { margin-right: 8px; }
  .by button { height: 28px; padding: 0 11px; }
  .by button[aria-pressed='true'] { background: var(--card-up); color: var(--text); }
  .round:disabled { opacity: 0.35; cursor: default; background: none; }
  .toggle { height: 32px; padding: 0 13px; margin-right: 6px; border-radius: 16px; font-weight: 550; color: var(--faint); box-shadow: inset 0 0 0 1px var(--line); text-decoration: line-through; }
  .toggle[aria-pressed='true'] { color: var(--text); background: var(--card); box-shadow: none; text-decoration: none; }
  .toggle:hover { background: var(--card-up); }
  .off { color: var(--accent); font-weight: 600; margin-right: 10px; }
  .empty { flex: 1; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 12px; padding: 24px 24px 12vh; text-align: center; }
  .empty h1 { margin: 0; font-size: 28px; letter-spacing: -0.02em; }
  .empty p { margin: 0; color: var(--soft); }
  code { font: 13.5px var(--mono); background: var(--card); padding: 8px 13px; border-radius: 8px; }
  p code { padding: 2px 6px; }
  .empty button { height: 38px; padding: 0 18px; border-radius: 19px; background: var(--text); color: var(--bg); font-weight: 600; }
  @media (max-width: 1400px) { .pick:not(.by) span { display: none; } }
  @media (max-width: 760px) {
    header { flex-wrap: wrap; gap: 4px 10px; padding: 8px 10px; }
    .by { margin-right: 4px; } .by button, .toggle { padding: 0 9px; } .tools { gap: 0; }
    header > :global(.search) { order: 3; flex-basis: 100%; max-width: none; }
  }
</style>
