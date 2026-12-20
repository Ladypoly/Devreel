<script lang="ts">
  let { text }: { text: string } = $props();
  let html = $state('');

  // Loaded on first use. Agents paste anything into a body, so it is cleaned before display.
  $effect(() => {
    const src = text;
    let live = true;
    Promise.all([import('marked'), import('dompurify')]).then(([{ marked }, { default: purify }]) => {
      const out = purify.sanitize(marked.parse(src, { async: false, breaks: true }), {
        FORBID_TAGS: ['style', 'form', 'input', 'button', 'img'],
        FORBID_ATTR: ['style', 'id', 'class'],
      });
      if (live) html = out.replaceAll('<a ', '<a target="_blank" rel="noreferrer noopener" ');
    });
    return () => (live = false);
  });
</script>

<div class="md">{#if html}{@html html}{:else}<p class="raw">{text}</p>{/if}</div>

<style>
  .md { overflow-wrap: anywhere; line-height: 1.55; }
  .raw { white-space: pre-wrap; }
  .md :global(p), .md :global(ul), .md :global(ol), .md :global(pre) { margin: 0 0 0.8em; }
  .md :global(ul), .md :global(ol) { padding-left: 1.3em; }
  .md :global(h1), .md :global(h2), .md :global(h3) { font-size: 1.1em; margin: 1.2em 0 0.4em; }
  .md > :global(:first-child) { margin-top: 0; }
  .md > :global(:last-child) { margin-bottom: 0; }
  .md :global(code) { font: 0.9em var(--mono); background: var(--card-up); padding: 0.1em 0.35em; border-radius: 4px; }
  .md :global(pre) { background: var(--card-up); padding: 10px 12px; border-radius: 8px; overflow: auto; }
  .md :global(pre code) { background: none; padding: 0; }
  .md :global(a) { color: var(--decision); text-decoration: underline; text-underline-offset: 2px; }
  .md :global(table) { border-collapse: collapse; margin: 0 0 0.8em; font-variant-numeric: tabular-nums; }
  .md :global(th), .md :global(td) { padding: 5px 18px 5px 0; text-align: left; border-bottom: 1px solid var(--line); }
  .md :global(th) { font-weight: 600; color: var(--soft); }
  .md :global(blockquote) { margin: 0 0 0.8em; color: var(--soft); font-style: italic; }
</style>
