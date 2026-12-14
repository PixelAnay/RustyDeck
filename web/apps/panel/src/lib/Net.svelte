<script lang="ts">
  import { formatRate, sparkPath, type WidgetCfg } from './widgets';
  let { cfg, data }: { cfg: WidgetCfg; data: { rxBps?: number; txBps?: number; rxHistory?: number[] } | undefined } = $props();
  const path = $derived(sparkPath(data?.rxHistory ?? []));
</script>

<div class="label">{cfg.label ?? 'Network'}</div>
{#if data && typeof data.rxBps === 'number'}
  <div class="value" style="font-size:24px">Down {formatRate(data.rxBps)}</div>
  <div class="label">Up {formatRate(data.txBps ?? 0)}</div>
  <svg class="spark" viewBox="0 0 100 100" preserveAspectRatio="none" aria-hidden="true"><path d={path} /></svg>
{:else}
  <div class="empty">Waiting for data</div>
{/if}
