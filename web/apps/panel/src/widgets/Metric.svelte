<script lang="ts">
  import type { WidgetContext } from '@rustydeck/sdk';
  import { Icon } from '@rustydeck/ui';
  import Chart from './Chart.svelte';
  import ScaleLine from './ScaleLine.svelte';
  import { useStore, useTopic } from './use.svelte';
  import { defaultLabel, formatField, fraction, gaugeGeometry, historyKey, levelOf, numberAt, rangeOf, resolveMetric, seriesAt, splitUnit } from './metrics';

  type Options = { style?: 'tile' | 'gauge' | 'chart'; label?: string } & Record<string, unknown>;
  let { ctx }: { ctx: WidgetContext<Options> } = $props();
  const opts = useStore(ctx.options);
  const ref = $derived(resolveMetric(opts.value));
  const topic = useTopic<Record<string, unknown>>(ctx, () => ref?.topic);

  const value = $derived(ref ? numberAt(topic.state.value, ref.field) : null);
  const history = $derived(ref ? seriesAt(topic.state.value, historyKey(ref.field)) : []);
  const parts = $derived(ref && value !== null ? splitUnit(formatField(ctx.fmt, ref.field, value)) : null);
  const label = $derived(typeof opts.value.label === 'string' ? opts.value.label : ref ? defaultLabel(ctx.t, ref.topic) : '');
  const range = $derived(ref ? rangeOf(ref.field, opts.value) : null);
  const frac = $derived(fraction(value, range));
  const level = $derived(levelOf(value, opts.value));
  const style = $derived(opts.value.style === 'gauge' || opts.value.style === 'chart' ? opts.value.style : 'tile');
  const gauge = $derived(gaugeGeometry(frac));
  const chartMax = $derived(range?.max);
</script>

<div class="w-label">{label}</div>

{#snippet readout(hero: boolean)}
  {#if parts}
    <span class="num {hero ? 'w-hero' : 'w-value'}" data-level={level}>{parts[0]}</span>{#if parts[1]}<span class="unit">{parts[1]}</span>{/if}
  {:else}
    <span class="w-nodata">{'\u2002'}{ref?.field === 'tempC' && topic.state.status === 'live' ? ctx.t('widget.metric.noSensor') : ctx.t('common.noData')}</span>
  {/if}
{/snippet}

{#snippet flag()}
  {#if level !== 'ok'}
    <div class="flag" data-level={level}><Icon name="warning-fill" size={16} /><span>{ctx.t(level === 'crit' ? 'widget.metric.critical' : 'widget.metric.high')}</span></div>
  {/if}
{/snippet}

{#if style === 'gauge'}
  <div class="gauge">
    <svg viewBox="0 0 100 100" aria-hidden="true" preserveAspectRatio="xMidYMid meet">
      <path class="arc" d={gauge.arc} />
      {#each gauge.ticks as t, i (i)}<line class="tick" class:major={t.major} x1={t.x1} y1={t.y1} x2={t.x2} y2={t.y2} />{/each}
      {#if gauge.needle}<line class="needle" x1={gauge.needle.x1} y1={gauge.needle.y1} x2={gauge.needle.x2} y2={gauge.needle.y2} />{/if}
    </svg>
    <div class="center">{@render readout(false)}{@render flag()}</div>
  </div>
{:else if style === 'chart'}
  <div class="row">{@render readout(false)}{@render flag()}</div>
  <Chart values={history} max={chartMax} label={ctx.t('widget.chart.label', { label })} />
{:else}
  <div class="w-main">{@render readout(true)}</div>
  {@render flag()}
  <ScaleLine {frac} />
{/if}

<style>
  .row { display: flex; align-items: baseline; gap: var(--space-3); flex-wrap: wrap; }
  [data-level='warn'] { color: var(--warn); }
  [data-level='crit'] { color: var(--crit); }
  .flag { display: flex; align-items: center; gap: var(--space-2); font-size: var(--fs-label); font-weight: 500; }
  .gauge { position: relative; flex: 1; min-height: 0; display: flex; justify-content: center; }
  .gauge svg { height: 100%; max-width: 100%; aspect-ratio: 1; }
  .center { position: absolute; inset: 0; display: flex; flex-direction: column; align-items: center; justify-content: center; padding-top: 12%; text-align: center; }
  .arc { fill: none; stroke: var(--border); stroke-width: 1.5; }
  .tick { stroke: var(--text-muted); stroke-width: 1; }
  .tick.major { stroke-width: 1.6; }
  .needle { stroke: var(--accent); stroke-width: 3; stroke-linecap: butt; }
</style>