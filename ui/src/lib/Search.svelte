<script lang="ts">
  import { app } from './app.svelte';
  import Agent from './Agent.svelte';
  import Icon from './Icon.svelte';
  import { KIND_ICON } from './format';
  import { FILTERS, type FilterKey, type Kind } from './types';

  let input: HTMLInputElement;
  let root: HTMLDivElement;
  let open = $state(false);
  let draft = $state(app.text);
  let timer = 0;

  // Text changes from outside: back button, project switch, "Clear".
  $effect(() => {
    if (document.activeElement !== input || !app.text) draft = app.text;
  });

  const FIXED: Record<string, [string, string][]> = {
    media: [['image', 'Images'], ['video', 'Videos'], ['audio', 'Audio']],
    since: [['24h', 'Last 24 hours'], ['7d', 'Last 7 days'], ['30d', 'Last 30 days']],
  };
  const NAMES: Record<FilterKey, string> = { media: 'Media', kind: 'Kind', agent: 'Agent', since: 'When', tag: 'Tag', branch: 'Branch', subject: 'Subject' };
  const ORDER: FilterKey[] = ['media', 'kind', 'agent', 'since', 'tag', 'branch', 'subject'];

  const word = $derived(draft.split(/\s+/).pop()!.toLowerCase());
  /** "tag:ui" narrows the panel to tags that contain "ui". */
  const scoped = $derived(FILTERS.find((f) => word.startsWith(f + ':')));
  const groups = $derived(
    ORDER.filter((k) => !app.filters[k] && (!scoped || scoped === k))
      .map((key) => {
        const all: { value: string; text: string; n?: number }[] = FIXED[key]
          ? FIXED[key].map(([value, text]) => ({ value, text }))
          : (app.facets?.[key as 'kind'] ?? []).map(([value, n]) => ({ value, text: value, n }));
        const q = scoped ? word.slice(scoped.length + 1) : word;
        const hits = q ? all.filter((o) => o.text.toLowerCase().includes(q)) : all;
        return { key, hits: hits.slice(0, scoped ? 40 : 12) };
      })
      .filter((g) => g.hits.length),
  );

  function typed() {
    // "kind:bug " turns into a filter.
    const m = draft.match(/(?:^|\s)(\w+):(\S+)\s$/);
    const key = m && FILTERS.find((f) => f === m[1]);
    if (m && key) {
      draft = draft.slice(0, m.index).trim();
      app.text = draft;
      app.setFilter(key, m[2]);
      return;
    }
    clearTimeout(timer);
    timer = window.setTimeout(() => app.setText(scoped ? draft.replace(/\S+$/, '').trim() : draft), 130);
  }

  function choose(key: FilterKey, value: string) {
    clearTimeout(timer);
    // The word that found this filter has done its job.
    if (word) draft = draft.replace(/\S+$/, '').trim();
    app.text = draft;
    app.setFilter(key, value);
    input.focus();
  }

  function key(e: KeyboardEvent) {
    if (e.key === 'Backspace' && !draft) {
      const last = FILTERS.findLast((f) => app.filters[f]);
      if (last) app.setFilter(last);
    } else if (e.key === 'Escape') {
      open = false;
      input.blur();
    } else if (e.key === 'Enter') {
      open = false;
    }
  }

  function global(e: KeyboardEvent) {
    const typing = (e.target as Element).closest?.('input, textarea');
    if (!app.open && !typing && (e.key === '/' || (e.key === 'k' && (e.ctrlKey || e.metaKey)))) {
      e.preventDefault();
      input.focus();
    }
  }
</script>

<svelte:window onkeydown={global} onpointerdown={(e) => { if (!root.contains(e.target as Node)) open = false; }} />

<div class="search" bind:this={root} onfocusout={(e) => { if (e.relatedTarget && !root.contains(e.relatedTarget as Node)) open = false; }}>
  <div class={["field", { open }]}>
    <Icon d="M10.5 4a6.5 6.5 0 100 13 6.5 6.5 0 000-13zM15.5 15.5L20 20" size={18} />
    {#each FILTERS as f (f)}
      {#if app.filters[f]}
        <button class="chip" onclick={() => app.setFilter(f)} aria-label="Remove filter {f} {app.filters[f]}">
          <small>{f}</small>{app.filters[f]}<Icon d="M7 7l10 10M17 7L7 17" size={13} width={2.4} />
        </button>
      {/if}
    {/each}
    <input
      bind:this={input}
      bind:value={draft}
      oninput={() => { open = true; typed(); }}
      onfocus={() => (open = true)}
      onkeydown={key}
      placeholder={app.filtered ? '' : 'Search entries'}
      aria-label="Search entries"
      spellcheck="false"
      autocomplete="off"
    />
    {#if app.filtered}
      <span class="count" aria-live="polite">{app.index.s.length.toLocaleString('en')}</span>
      <button class="clear" onclick={() => { draft = ''; app.clearFilters(); }}>Clear</button>
    {:else}<kbd>/</kbd>{/if}
  </div>
  {#if open && groups.length}
    <div class="panel">
      {#each groups as g (g.key)}
        <section>
          <h3>{NAMES[g.key]}</h3>
          <div>
            {#each g.hits as o (o.value)}
              <button class="opt {g.key === 'kind' ? o.value : ''}" onclick={() => choose(g.key, o.value)}>
                {#if g.key === 'kind'}<Icon d={KIND_ICON[o.value as Kind]} size={14} width={2} />{/if}
                {#if g.key === 'agent'}<Agent name={o.value} />{:else}{o.text}{/if}
                {#if o.n}<span>{o.n.toLocaleString('en')}</span>{/if}
              </button>
            {/each}
          </div>
        </section>
      {/each}
    </div>
  {/if}
</div>

<style>
  .search { position: relative; flex: 1; max-width: 680px; min-width: 0; }
  .field { display: flex; align-items: center; gap: 6px; min-height: 42px; padding: 0 6px 0 13px; border-radius: 21px; background: var(--card); color: var(--soft); }
  .field.open { background: var(--card-up); }
  input { flex: 1; min-width: 60px; height: 42px; border: 0; background: none; outline: none; color: var(--text); padding: 0 4px; font-size: 15px; }
  input::placeholder { color: var(--faint); opacity: 1; }
  kbd { font: 12px var(--mono); border: 1px solid var(--line); border-radius: 5px; padding: 1px 7px; margin-right: 8px; color: var(--faint); }
  .chip { display: inline-flex; align-items: center; gap: 5px; height: 28px; padding: 0 8px 0 10px; border-radius: 14px; background: var(--text); color: var(--bg); font-weight: 600; font-size: 13px; white-space: nowrap; max-width: 200px; overflow: hidden; }
  .chip small { font-weight: 500; opacity: 0.65; font-size: 12px; }
  .count { font-variant-numeric: tabular-nums; font-size: 13px; padding: 0 4px; }
  .clear { height: 30px; padding: 0 12px; border-radius: 15px; font-weight: 600; font-size: 13px; color: var(--text); }
  .clear:hover { background: var(--line); }
  .panel { position: absolute; inset: calc(100% + 6px) 0 auto; z-index: 20; padding: 8px 16px 16px; border-radius: 18px; background: var(--card-up); box-shadow: var(--shade); max-height: min(70vh, 560px); overflow: auto; }
  section { display: grid; grid-template-columns: 64px 1fr; gap: 8px; padding-top: 10px; }
  h3 { margin: 0; font-size: 12.5px; font-weight: 500; line-height: 30px; color: var(--soft); }
  section div { display: flex; flex-wrap: wrap; gap: 6px; }
  .opt { display: inline-flex; align-items: center; gap: 6px; height: 30px; padding: 0 12px; border-radius: 15px; background: var(--card); font-size: 13px; font-weight: 550; }
  .opt:hover { background: var(--line); }
  .opt span { color: var(--faint); font-weight: 500; font-size: 12px; font-variant-numeric: tabular-nums; }
  .opt > :global(svg) { color: var(--k); }
  .milestone { --k: var(--milestone); } .release { --k: var(--release); } .decision { --k: var(--decision); }
  .bug { --k: var(--bug); } .fix { --k: var(--fix); } .commit { --k: var(--commit); } .note { --k: var(--note); }
  @media (max-width: 760px) { kbd, .count { display: none; } .panel { position: fixed; inset: 108px 8px auto; } }
</style>
