<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { app } from './app.svelte';
  import Icon from './Icon.svelte';
  import { FADE, append, draw, film, frameAt, keep, place, save, type Film, type Frame } from './replay';

  const SPEEDS = [1, 2, 4];
  const calm = matchMedia('(prefers-reduced-motion: reduce)').matches;

  let root: HTMLDivElement;
  let canvas: HTMLCanvasElement;
  let rail: HTMLDivElement;
  let f = $state.raw<Film | null>(null);
  let playing = $state(true);
  let speed = $state(1);
  let idle = $state(false);
  let at = $state(0); // frame on screen
  let x = $state(0);
  let progress = $state(-1); // of the video file; -1 = none being written
  let failed = $state('');

  let t = 0;
  let dirty = true;
  let job: AbortController | null = null;

  /** Asked for, but not there yet. */
  const waits = (n: Frame) => !!n.item?.m?.blur && !!n.ready && !n.done;

  onMount(() => {
    const back = document.activeElement as HTMLElement | null;
    const name = app.projects.find((p) => p.id === app.project)?.name ?? app.project;
    const c = canvas.getContext('2d', { alpha: false })!;
    let raf = 0;
    let last = 0;
    let gone = false;
    root.focus();
    awake();
    Promise.all([film(app.index, name), document.fonts.load("600 40px 'Instrument Sans Variable'")]).then(([made]) => {
      if (gone) return;
      f = made;
      keep(made, 0);
      raf = requestAnimationFrame(loop);
    });

    function loop(now: number) {
      raf = requestAnimationFrame(loop);
      const film = f!;
      const dt = Math.min(100, last ? now - last : 0);
      last = now;
      if (playing && t < film.total) {
        let to = Math.min(film.total, t + dt * speed);
        // Waits for a slow picture instead of showing a hole.
        const next = film.frames[frameAt(film, t) + 1];
        if (next && to >= next.start && waits(next)) to = t;
        if (to !== t) dirty = true;
        t = to;
      }
      const i = frameAt(film, t);
      const shown = film.frames[i];
      if (i !== at) {
        film.frames[at]?.clip?.pause();
        at = i;
        keep(film, i);
      }
      if (shown.clip) {
        if (playing === shown.clip.paused) {
          if (playing) shown.clip.play().catch(() => {});
          else shown.clip.pause();
        }
        dirty = true;
      }
      if (waits(shown)) dirty = true;
      const W = Math.round(canvas.clientWidth * devicePixelRatio);
      const H = Math.round(canvas.clientHeight * devicePixelRatio);
      if (canvas.width !== W || canvas.height !== H) {
        canvas.width = W;
        canvas.height = H;
        dirty = true;
      }
      if (!dirty) return;
      dirty = waits(shown);
      draw(c, W, H, Math.max(Math.min(W / 1920, H / 1080), 0.5 * devicePixelRatio), film, t, calm);
      x = place(film, t);
    }
    return () => {
      gone = true;
      cancelAnimationFrame(raf);
      clearTimeout(timer);
      job?.abort();
      // The page behind is out of reach until this is gone.
      void tick().then(() => back?.focus({ preventScroll: true }));
    };
  });

  // Left open at its end, it shows what agents add: a wall display.
  $effect(() => {
    const seqs = [...app.fresh].sort((a, b) => a - b);
    if (!seqs.length) return;
    void app.want(seqs).then(() => {
      if (!f) return;
      for (const s of seqs) {
        const item = app.items.get(s);
        if (item && f.frames.every((o) => o.item?.seq !== s)) append(f, item);
      }
      keep(f, at);
    });
  });

  let timer = 0;
  function awake() {
    idle = false;
    clearTimeout(timer);
    timer = window.setTimeout(() => (idle = playing && progress < 0 && !root.querySelector('button:focus-visible')), 2200);
  }
  function go(to: number) {
    if (!f) return;
    t = Math.max(0, Math.min(f.total, to));
    dirty = true;
  }
  /** Past the crossfade, so a paused film shows one picture. */
  const frame = (i: number) => f && go(f.frames[i].start + (i ? FADE + 1 : 0));
  const step = (by: number) => f && frame(Math.max(0, Math.min(f.frames.length - 1, frameAt(f, t) + by)));
  function toggle() {
    if (progress >= 0) return;
    const again = !!f && t >= f.total;
    if (again) go(0);
    playing = again || !playing;
    awake();
  }
  function key(e: KeyboardEvent) {
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    if (e.key === 'Escape') app.replay = false;
    else if (e.key === ' ' && !(e.target as Element).closest('button')) toggle();
    else if (e.key === 'ArrowRight') step(1);
    else if (e.key === 'ArrowLeft') step(-1);
    else if (e.key === 'Home') go(0);
    else if (e.key === 'End') step(Infinity);
    else if (e.key === 'Tab') {
      const all = [...root.querySelectorAll<HTMLElement>('button:not(:disabled), [role=slider]')];
      const edge = e.shiftKey ? all[0] : all[all.length - 1];
      awake();
      if (document.activeElement !== edge && !(e.shiftKey && document.activeElement === root)) return;
      (e.shiftKey ? all[all.length - 1] : all[0]).focus();
    } else return;
    e.preventDefault();
  }

  let drag = false;
  function scrub(e: PointerEvent) {
    if (!f) return;
    const r = rail.getBoundingClientRect();
    const to = (e.clientX - r.left) / r.width;
    let best = 0;
    f.frames.forEach((o, i) => {
      if (Math.abs(o.x - to) < Math.abs(f!.frames[best].x - to)) best = i;
    });
    frame(best);
  }

  async function video() {
    if (!f || progress >= 0) return;
    job = new AbortController();
    progress = 0;
    failed = '';
    playing = false;
    try {
      const blob = await save(f, (p) => (progress = p), job.signal);
      if (blob) {
        const a = document.createElement('a');
        a.href = URL.createObjectURL(blob);
        a.download = `${app.project}-replay.mp4`;
        a.click();
        setTimeout(() => URL.revokeObjectURL(a.href), 60_000);
      }
    } catch (e) {
      failed = (e as Error).message;
    }
    progress = -1;
  }
</script>

<svelte:window onkeydown={key} />

<div class={['replay', { idle }]} role="dialog" aria-modal="true" aria-label="Replay" tabindex="-1" bind:this={root} onpointermove={awake}>
  <canvas bind:this={canvas} onclick={toggle}></canvas>
  <p class="sr" aria-live={playing ? 'off' : 'polite'}>{f?.frames[at].title}</p>
  {#if f && f.frames.length < 2}<p class="none">No pictures or milestones to show.</p>{/if}
  <div class="tools">
    {#if progress >= 0}
      <span class="busy" role="status">Writing video, {Math.round(progress * 100)}%</span>
      <button class="word" onclick={() => job?.abort()}>Cancel</button>
    {:else}
      {#if failed}<span class="busy" role="alert">{failed}</span>{/if}
      <button class="word" onclick={video} disabled={!f || f.frames.length < 2}>Save video</button>
      <button class="word" onclick={() => (speed = SPEEDS[(SPEEDS.indexOf(speed) + 1) % SPEEDS.length])} aria-label="Speed, now {speed} times">{speed}×</button>
      <button class="round" onclick={toggle} aria-label={playing ? 'Pause' : 'Play'}><Icon d={playing ? 'M8 5v14M16 5v14' : 'M7 4.5v15l12-7.5z'} /></button>
    {/if}
    <button class="round" onclick={() => (app.replay = false)} aria-label="Close"><Icon d="M6 6l12 12M18 6L6 18" /></button>
  </div>
  <div
    class="rail"
    bind:this={rail}
    role="slider"
    tabindex="0"
    aria-label="Time"
    aria-valuemin="0"
    aria-valuemax="100"
    aria-valuenow={Math.round(x * 100)}
    aria-valuetext={f?.frames[at].date}
    onpointerdown={(e) => { drag = true; rail.setPointerCapture(e.pointerId); scrub(e); }}
    onpointermove={(e) => drag && scrub(e)}
    onpointerup={() => (drag = false)}
    onpointercancel={() => (drag = false)}
  ></div>
</div>

<style>
  .replay { position: fixed; inset: 0; z-index: 60; background: #0b0e0f; color: #edf1f1; outline: none; --card-up: #2a3133; --text: #edf1f1; --soft: #c3ccce; }
  canvas { width: 100%; height: 100%; display: block; }
  .tools { position: absolute; top: 12px; right: 14px; display: flex; align-items: center; gap: 6px; transition: opacity 0.25s; }
  .tools > button { background: #191d1fd9; }
  .tools > button:hover { background: var(--card-up); }
  .word { height: 36px; padding: 0 15px; border-radius: 18px; font-weight: 600; }
  .word:disabled { opacity: 0.4; cursor: default; }
  .busy { padding: 7px 14px; border-radius: 18px; background: #191d1fd9; font-variant-numeric: tabular-nums; }
  .rail { position: absolute; inset: auto min(5%, 3.65vw) 0; height: 64px; cursor: pointer; touch-action: none; border-radius: 6px; }
  .idle { cursor: none; }
  .idle .tools { opacity: 0; }
  .none { position: absolute; inset: auto 0 40%; text-align: center; color: var(--soft); }
  .sr { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); }
</style>
