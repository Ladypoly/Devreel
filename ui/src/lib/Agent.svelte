<script lang="ts">
  import { agentColor } from './format';
  let { name, label = true }: { name: string; label?: boolean } = $props();
</script>

<span class="agent" title={name}>
  <i style:background={agentColor(name)}>{name[0]?.toUpperCase()}</i>{#if label}{name}{/if}
</span>

<style>
  .agent { display: inline-flex; align-items: center; gap: 6px; min-width: 0; white-space: nowrap; }
  i { display: grid; place-items: center; width: 17px; height: 17px; border-radius: 50%; color: #14181a; font: 700 10px/1 'Instrument Sans Variable', sans-serif; flex: none; }
</style>
