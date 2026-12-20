<script lang="ts">
  import { app, thumb } from './app.svelte';
  import Agent from './Agent.svelte';
  import Audio from './Audio.svelte';
  import Compare from './Compare.svelte';
  import Icon from './Icon.svelte';
  import Markdown from './Markdown.svelte';
  import Video from './Video.svelte';
  import ZoomImage from './ZoomImage.svelte';
  import { KIND_ICON, blur, full } from './format';
  import type { Entry, FilterKey, Link } from './types';

  let { e }: { e: Entry } = $props();

  const WAVE = 'M4 10v4M8 6v12M12 9v6M16 4v16M20 10v4';

  let w = $state(0);
  let h = $state(0);
  let which = $state(0);
  let panel = $state(localStorage.panel !== '0');
  let copied = $state(false);
  let dialog: HTMLDivElement;

  let shownId = '';
  $effect.pre(() => {
    if (e.id !== shownId) which = 0;
    shownId = e.id;
  });
  $effect(() => dialog.focus());

  const m = $derived(e.media[which] ?? null);
  const type = $derived(m?.mime.split('/')[0] ?? 'text');
  const strip = $derived(type === 'video' && m?.meta?.sprite ? 54 : 0);
  const fit = $derived.by(() => {
    const mw = m?.w || 1280;
    const mh = m?.h || 720;
    // Small pixel art may grow, but not into mush.
    const s = Math.min(w / mw, (h - strip) / mh, type === 'video' ? 2 : 3);
    return { w: Math.max(1, Math.floor(mw * s)), h: Math.max(1, Math.floor(mh * s)) };
  });

  const can = $derived(e.versions > 1 && (type === 'image' || type === 'video') && which === 0);
  const here = $derived(app.index ? app.place(e.seq) : -1);
  const near = $derived(here < 0 ? [] : app.index.s.slice(Math.max(0, here - 9), here + 10));
  $effect(() => void app.want(near));

  function key(k: KeyboardEvent) {
    if (k.ctrlKey || k.metaKey || k.altKey) return;
    const media = (k.target as Element).closest?.('video');
    const comparing = app.vs !== null;
    if (k.key === 'Escape' && comparing) app.setVs(null);
    else if (k.key === 'Escape') app.close();
    else if (k.key === 'c' && can) app.setVs(comparing ? null : '');
    else if (comparing && k.key.startsWith('Arrow')) return; // moves the slider
    else if (k.key === 'ArrowRight' && !media) app.step(1);
    else if (k.key === 'ArrowLeft' && !media) app.step(-1);
    else if (k.key === 'ArrowDown' && e.media.length > 1) which = Math.min(e.media.length - 1, which + 1);
    else if (k.key === 'ArrowUp' && e.media.length > 1) which = Math.max(0, which - 1);
    else if (k.key === 'i') toggle();
    else if (k.key === 'Tab') return trap(k);
    else return;
    k.preventDefault();
  }
  function trap(k: KeyboardEvent) {
    const all = [...dialog.querySelectorAll<HTMLElement>('button, a[href], video, input')].filter((n) => n.offsetParent);
    const edge = k.shiftKey ? all[0] : all[all.length - 1];
    if (document.activeElement !== edge && !(k.shiftKey && document.activeElement === dialog)) return;
    k.preventDefault();
    (k.shiftKey ? all[all.length - 1] : all[0])?.focus();
  }
  function toggle() {
    panel = !panel;
    localStorage.panel = panel ? '1' : '0';
  }
  async function copy() {
    await navigator.clipboard.writeText(e.id);
    copied = true;
    setTimeout(() => (copied = false), 1400);
  }
  const only = (f: FilterKey, v: string) => app.filterOnly(f, v);
</script>

<svelte:window onkeydown={key} />

{#snippet link(l: Link)}
  {#if l.title}
    <button class="link {l.kind}" onclick={() => app.show(l.target, 'step')}><Icon d={KIND_ICON[l.kind!]} size={15} width={2} /><span>{l.title}</span></button>
  {:else if /^https?:\/\//.test(l.target)}
    <a class="link" href={l.target} target="_blank" rel="noreferrer noopener"><Icon d="M9 15l6-6M10 6l2-2a4.2 4.2 0 016 6l-2 2M14 18l-2 2a4.2 4.2 0 01-6-6l2-2" size={15} /><span>{l.target.replace(/^https?:\/\//, '')}</span></a>
  {/if}
{/snippet}

<div class="box" role="dialog" aria-modal="true" aria-label={e.title} tabindex="-1" bind:this={dialog}>
  <div class="main">
    <header>
      <button class="round" onclick={() => app.close()} aria-label="Close"><Icon d="M6 6l12 12M18 6L6 18" /></button>
      <i></i>
      {#if e.media.length > 1}<span class="n">{which + 1} of {e.media.length}</span>{/if}
      {#if can}
        <button class={['compare', { on: app.vs !== null }]} onclick={() => app.setVs(app.vs === null ? '' : null)} aria-pressed={app.vs !== null}>
          <Icon d="M12 3v18M3.5 6H9v12H3.5zM15 6h5.5v12H15z" size={17} />Compare
        </button>
      {/if}
      <button class={["round", { on: panel }]} onclick={toggle} aria-label="Details" aria-pressed={panel}><Icon d="M12 11v6M12 7.5v.01M12 3a9 9 0 100 18 9 9 0 000-18z" /></button>
    </header>
    {#if app.vs !== null}
      <Compare {e} />
    {:else}
    <div class="stage">
      <div class="fit" bind:clientWidth={w} bind:clientHeight={h}>
        {#if w && m && type === 'image'}
          <ZoomImage {m} w={fit.w} h={fit.h} alt={m.caption || e.title} hero={app.hero === e.seq} />
        {:else if w && m && type === 'video'}
          <Video {m} w={fit.w} h={fit.h} hero={app.hero === e.seq} />
        {:else if m && type === 'audio'}
          {#key m.hash}<Audio {m} />{/key}
        {:else if !m}
          <article class={e.kind}>
            <span class="kind"><Icon d={KIND_ICON[e.kind]} size={18} width={2} />{e.kind}</span>
            <h1>{e.title}</h1>
            {#if e.body}<Markdown text={e.body} />{/if}
          </article>
        {/if}
      </div>
      {#if here > 0}<button class="round side left" onclick={() => app.step(-1)} aria-label="Newer entry"><Icon d="M15 5l-7 7 7 7" size={26} /></button>{/if}
      {#if here >= 0 && here < app.index.s.length - 1}<button class="round side right" onclick={() => app.step(1)} aria-label="Older entry"><Icon d="M9 5l7 7-7 7" size={26} /></button>{/if}
    </div>
    <nav aria-label="Nearby entries">
      {#each near as seq (seq)}
        {const it = $derived(app.items.get(seq))}
        <button class={["near", it?.kind, { on: seq === e.seq }]} title={it?.title} aria-label={it?.title ?? 'Entry'} onclick={() => it && app.show(it.id, 'step')}
          style:background-image={it?.m?.blur ? `url(${thumb(it.m.hash, '256.webp')}), ${blur(it.m)}` : ''}>
          {#if it && !it.m?.blur}<Icon d={it.m ? WAVE : KIND_ICON[it.kind]} size={18} />{/if}
        </button>
      {/each}
    </nav>
    {/if}
  </div>

  {#if panel}
    <aside class={e.kind}>
      {#if m}
        <span class="kind"><Icon d={KIND_ICON[e.kind]} size={16} width={2} />{e.kind}</span>
        <h1>{e.title}</h1>
        {#if m.caption}<p class="caption">{m.caption}</p>{/if}
        {#if m.error}<p class="caption">No preview: {m.error}</p>{/if}
      {/if}
      {#if e.media.length > 1}
        <div class="media">
          {#each e.media as a, i (i)}
            <button class={{ on: i === which }} onclick={() => (which = i)} aria-label="File {i + 1}" style:background-image={a.blur ? `url(${thumb(a.hash, '256.webp')})` : ''}>
              {#if !a.blur}<Icon d={WAVE} size={18} />{/if}
            </button>
          {/each}
        </div>
      {/if}
      {#if m && e.body}<Markdown text={e.body} />{/if}
      {#if e.links.length || e.backlinks.length}
        <div class="links">{#each e.links as l (l.target)}{@render link(l)}{/each}{#each e.backlinks as l (l.target)}{@render link(l)}{/each}</div>
      {/if}
      <dl>
        <dt>By</dt><dd><button onclick={() => only('agent', e.agent)}><Agent name={e.agent} /></button>{#if e.model}<small>{e.model}</small>{/if}</dd>
        <dt>When</dt><dd>{full(e.ts)}</dd>
        {#if e.branch}<dt>Branch</dt><dd><button class="mono" onclick={() => only('branch', e.branch!)}>{e.branch}</button></dd>{/if}
        {#if e.commit}<dt>Commit</dt><dd class="mono">{e.commit}</dd>{/if}
        {#if e.subject}<dt>Subject</dt><dd><button onclick={() => only('subject', e.subject!)}>{e.subject}{#if e.versions > 1}<small>{e.versions} versions</small>{/if}</button></dd>{/if}
        {#if m?.w}<dt>Size</dt><dd>{m.w} × {m.h}</dd>{/if}
        <dt>Id</dt><dd><button class="mono" onclick={copy} title="Copy, to point an agent at this entry">{copied ? 'Copied' : e.id}</button></dd>
      </dl>
      {#if e.tags.length}<div class="tags">{#each e.tags as t (t)}<button onclick={() => only('tag', t)}>{t}</button>{/each}</div>{/if}
    </aside>
  {/if}
</div>

<style>
  .box { position: fixed; inset: 0; z-index: 50; display: flex; background: var(--bg); outline: none; }
  .main { flex: 1; min-width: 0; display: flex; flex-direction: column; }
  header { display: flex; align-items: center; gap: 6px; padding: 10px 14px; }
  header i { flex: 1; }
  .n { color: var(--soft); font-variant-numeric: tabular-nums; }
  .compare { display: flex; align-items: center; gap: 7px; height: 34px; padding: 0 14px; margin-right: 4px; border-radius: 17px; background: var(--card); font-weight: 600; }
  .compare:hover { background: var(--card-up); }
  .compare.on { background: var(--text); color: var(--bg); }
  .round.on { color: var(--text); background: var(--card); }
  .stage { position: relative; flex: 1; min-height: 0; }
  .fit { position: absolute; inset: 0 68px; display: grid; place-items: center; }
  .side { position: absolute; top: 50%; translate: 0 -50%; width: 48px; height: 48px; }
  .left { left: 10px; } .right { right: 10px; }
  nav { display: flex; justify-content: center; gap: 4px; padding: 14px; height: 78px; overflow: hidden; }
  .near { width: 50px; height: 50px; flex: none; border-radius: 6px; background: var(--card) center / cover; display: grid; place-items: center; color: var(--k, var(--faint)); opacity: 0.6; transition: opacity 0.15s; }
  .near:hover { opacity: 1; }
  .near.on { opacity: 1; box-shadow: 0 0 0 2px var(--bg), 0 0 0 4px var(--text); }

  aside { width: 348px; flex: none; padding: 22px 24px; overflow: auto; background: var(--card); display: flex; flex-direction: column; gap: 14px; }
  aside > :global(*) { flex: none; }
  h1 { margin: 0; font-size: 21px; line-height: 1.25; font-weight: 650; letter-spacing: -0.015em; text-wrap: balance; overflow-wrap: anywhere; }
  .kind { display: flex; align-items: center; gap: 7px; font-weight: 600; font-size: 13px; color: var(--k); text-transform: capitalize; margin-bottom: -6px; }
  article { width: min(680px, 100%); max-height: 100%; overflow: auto; display: flex; flex-direction: column; gap: 18px; font-size: 16px; }
  article > :global(*) { flex: none; }
  article h1 { font-size: 34px; line-height: 1.15; letter-spacing: -0.025em; }
  .caption { margin: 0; color: var(--soft); }
  .media { display: flex; flex-wrap: wrap; gap: 6px; }
  .media button { width: 70px; height: 48px; border-radius: 6px; background: var(--card-up) center / cover; opacity: 0.65; display: grid; place-items: center; }
  .media .on, .media button:hover { opacity: 1; }
  .media .on { box-shadow: 0 0 0 2px var(--card), 0 0 0 4px var(--text); }
  .links { display: grid; gap: 4px; }
  .link { display: flex; gap: 8px; align-items: center; text-align: left; padding: 8px 10px; border-radius: 8px; background: var(--card-up); min-width: 0; }
  .link > :global(svg) { color: var(--k); flex: none; }
  .link span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .link:hover { background: var(--line); }
  dl { display: grid; grid-template-columns: 64px 1fr; gap: 8px 10px; margin: 4px 0 0; font-size: 13.5px; }
  dt { color: var(--faint); }
  dd { margin: 0; min-width: 0; overflow-wrap: anywhere; }
  dd button { text-align: left; }
  dd button:hover { text-decoration: underline; text-underline-offset: 3px; }
  small { color: var(--faint); margin-left: 8px; font-size: 12.5px; }
  .tags { display: flex; flex-wrap: wrap; gap: 6px; }
  .tags button { height: 27px; padding: 0 11px; border-radius: 14px; background: var(--card-up); font-size: 13px; }
  .tags button:hover { background: var(--line); }
  .milestone { --k: var(--milestone); } .release { --k: var(--release); } .decision { --k: var(--decision); }
  .bug { --k: var(--bug); } .fix { --k: var(--fix); } .commit { --k: var(--commit); } .note { --k: var(--note); }
  @media (max-width: 860px) {
    .box { flex-direction: column; overflow: auto; }
    .main { flex: none; height: 72vh; }
    aside { width: auto; flex: 1 0 auto; }
    .fit { inset: 0 8px; }
    .side { width: 40px; height: 40px; background: #0b0e0fb5; color: #fff; }
  }
</style>
