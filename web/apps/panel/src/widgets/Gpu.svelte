<script lang="ts">
  import type { SysGpu, WidgetContext } from '@rustydeck/sdk';
  import './ext.css';
  import { useStore, useTopic } from './use.svelte';

  let { ctx }: { ctx: WidgetContext<{ label?: string }> } = $props();
  const opts = useStore(ctx.options);
  const topic = useTopic<SysGpu>(ctx, () => 'sys.gpu');
  const g = $derived(topic.state.value?.adapters?.[0]);
  const usage = $derived(typeof g?.load === 'number' ? g.load : null);
  const vramPct = $derived(typeof g?.vramUsedBytes === 'number' && typeof g?.vramTotalBytes === 'number' && g.vramTotalBytes > 0 ? Math.min(100, (g.vramUsedBytes / g.vramTotalBytes) * 100) : null);
</script>

<div class="w-label">{opts.value.label ?? g?.name ?? ctx.t('widget.gpu.name')}</div>
<div class="w-main">
  {#if usage === null}
    <span class="w-nodata">{'\u2002'}{ctx.t('common.noData')}</span>
  {:else}
    <span class="w-hero num">{ctx.fmt.percent(usage)}</span>
  {/if}
</div>
<div class="row">
  <span class="meta">{ctx.t('widget.gpu.temp')}</span><span class="name">{typeof g?.tempC === 'number' ? ctx.fmt.temperature(g.tempC) : ctx.t('common.noData')}</span>
  <span class="grow"></span>
  <span class="meta">{ctx.t('widget.gpu.memory')}</span><span class="name">{typeof g?.vramUsedBytes === 'number' ? ctx.fmt.bytes(g.vramUsedBytes) : ctx.t('common.noData')}</span>
</div>
{#if vramPct !== null}<div class="bar" role="img" aria-label={ctx.t('widget.gpu.memoryBar', { pct: Math.round(vramPct) })}><span style="width: {vramPct}%"></span></div>{/if}
