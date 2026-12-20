<script lang="ts">
  let { d, size = 20, width = 1.8 }: { d: string; size?: number; width?: number } = $props();
</script>

<svg viewBox="0 0 24 24" style:width="{size}px" style:height="{size}px" fill="none" stroke="currentColor" stroke-width={width} stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path {d} /></svg>
