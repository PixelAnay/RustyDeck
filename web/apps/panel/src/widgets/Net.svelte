<script lang="ts">
  import type { SysNet, WidgetContext } from '@rustydeck/sdk';
  import Chart from './Chart.svelte';
  import { useStore, useTopic } from './use.svelte';
  import { seriesAt, splitUnit } from './metrics';

  let { ctx }: { ctx: WidgetContext<{ topic?: string; label?: string }> } = $props();
  const opts = useStore(ctx.options);
  const topic = useTopic<SysNet>(ctx, () => opts.value.topic ?? 'sys.net');
  const net = $derived(topic.state.value);
  const down = $derived(typeof net?.rxBps === 'number' ? splitUnit(ctx.fmt.rate(net.rxBps)) : null);
  const up = $derived(typeof net?.txBps === 'number' ? splitUnit(ctx.fmt.rate(net.txBps)) : null);
  const label = $derived(opts.value.label ?? ctx.t('widget.net.name'));
</script>

<div class="w-label">{label}</div>
<div class="rates">
  <div><span class="w-label">{ctx.t('widget.net.down')}</span>
    {#if down}<span class="w-value num">{down[0]}</span><span class="unit">{down[1]}</span>{:else}<span class="w-nodata">{ctx.t('common.noData')}</span>{/if}</div>
  <div><span class="w-label">{ctx.t('widget.net.up')}</span>
    {#if up}<span class="w-value num">{up[0]}</span><span class="unit">{up[1]}</span>{:else}<span class="w-nodata">{ctx.t('common.noData')}</span>{/if}</div>
</div>
<Chart values={seriesAt(net, 'rxHistory')} label={ctx.t('widget.chart.label', { label: ctx.t('widget.net.down') })} />

<style>
  .rates { display: flex; flex-wrap: wrap; gap: var(--space-2) var(--space-5); align-items: baseline; }
  .rates > div { display: flex; align-items: baseline; gap: var(--space-2); }
</style>