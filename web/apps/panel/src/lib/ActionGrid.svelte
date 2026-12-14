<script lang="ts">
  import type { WidgetCfg } from './widgets';
  let { cfg, onact }: { cfg: WidgetCfg; onact: (id: string) => void } = $props();
</script>

<div class="label">{cfg.label ?? 'Actions'}</div>
<div class="actions">
  {#each cfg.actions ?? [] as a (a.id)}
    <button class="act" type="button" onclick={() => onact(a.id)}>{a.label}</button>
  {/each}
</div>
