<script lang="ts">
  import { sparkPath, type WidgetCfg } from './widgets';
  let { cfg, data }: { cfg: WidgetCfg; data: { usage?: number; history?: number[] } | undefined } = $props();
  const path = $derived(sparkPath(data?.history ?? [], 100));
</script>

<div class="label">{cfg.label ?? cfg.topic}</div>
{#if data && typeof data.usage === 'number'}
  <div class="value">{Math.round(data.usage)}<span class="unit">%</span></div>
  <svg class="spark" viewBox="0 0 100 100" preserveAspectRatio="none" aria-hidden="true"><path d={path} /></svg>
{:else}
  <div class="empty">Waiting for data</div>
{/if}
