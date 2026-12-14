<script lang="ts">
  import type { SysPower, WidgetContext } from '@rustydeck/sdk';
  import './ext.css';
  import { useStore, useTopic } from './use.svelte';

  let { ctx }: { ctx: WidgetContext<{ label?: string }> } = $props();
  const opts = useStore(ctx.options);
  const topic = useTopic<SysPower>(ctx, () => 'sys.power');
  const p = $derived(topic.state.value);
  const battery = $derived(p?.hasBattery === true);
  const pct = $derived(typeof p?.batteryPercent === 'number' ? Math.round(p.batteryPercent) : null);
  const source = $derived(p?.onAc === true ? 'widget.power.ac' : p?.onAc === false ? 'widget.power.battery' : null);
</script>

<div class="w-label">{opts.value.label ?? ctx.t('widget.power.name')}</div>
<div class="w-main">
  {#if battery && pct !== null}
    <span class="w-hero num">{ctx.fmt.percent(pct)}</span>
  {:else if source}
    <span class="w-hero">{ctx.t(source)}</span>
  {:else}
    <span class="w-nodata">{ctx.t('common.noData')}</span>
  {/if}
</div>
{#if battery && pct !== null}
  <div class="bar" role="img" aria-label={ctx.t('widget.power.level', { pct })}><span style="width: {pct}%"></span></div>
{/if}
<div class="chips">
  {#if source}<span class="chip" data-on="true">{ctx.t(source)}</span>{/if}
  {#if p?.charging === true}<span class="chip" data-on="true">{ctx.t('widget.power.charging')}</span>{/if}
  {#if p?.batterySaver === true}<span class="chip" data-on="true">{ctx.t('widget.power.saver')}</span>{/if}
  {#if typeof p?.secondsLeft === 'number'}<span class="chip">{ctx.t('widget.power.left', { time: ctx.fmt.duration(p.secondsLeft) })}</span>{/if}
</div>