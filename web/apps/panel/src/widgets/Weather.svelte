<script lang="ts">
  import type { WeatherNow, WidgetContext } from '@rustydeck/sdk';
  import { Icon, type IconName } from '@rustydeck/ui';
  import { useStore, useTopic } from './use.svelte';
  import { splitUnit } from './metrics';

  let { ctx }: { ctx: WidgetContext<{ units?: 'C' | 'F'; label?: string }> } = $props();
  const opts = useStore(ctx.options);
  const topic = useTopic<WeatherNow>(ctx, () => 'weather.now');
  const w = $derived(topic.state.value);
  // An explicit choice on the widget wins. Otherwise the owner's unit system from the settings decides.
  const unit = $derived(opts.value.units === 'F' || opts.value.units === 'C' ? opts.value.units : undefined);
  const temp = $derived(typeof w?.tempC === 'number' ? splitUnit(ctx.fmt.temperature(w.tempC, unit)) : null);
  const range = $derived(
    typeof w?.highC === 'number' && typeof w?.lowC === 'number'
      ? ctx.t('widget.weather.range', { high: ctx.fmt.temperature(w.highC, unit), low: ctx.fmt.temperature(w.lowC, unit) })
      : ''
  );
  const icons: Record<string, IconName> = { clear: 'sun', partly: 'cloud-sun', cloudy: 'cloud', rain: 'cloud-rain' };
  const cond = $derived(w?.condition && w.condition in icons ? w.condition : null);
</script>

<div class="w-label">{opts.value.label ?? w?.place ?? ctx.t('widget.weather.name')}</div>
<div class="w-main">
  {#if temp}
    <span class="w-hero num">{temp[0]}</span><span class="unit">{temp[1]}</span>
  {:else}
    <span class="w-nodata">{'\u2002'}{ctx.t('common.noData')}</span>
  {/if}
</div>
<div class="foot">
  {#if cond}<span class="cond"><Icon name={icons[cond] as IconName} size={24} /><span>{ctx.t(`widget.weather.${cond}`)}</span></span>{/if}
  {#if range}<span class="range num">{range}</span>{/if}
</div>

<style>
  .foot { display: flex; align-items: center; justify-content: space-between; gap: var(--space-3); flex-wrap: wrap; font-size: var(--fs-body); }
  .cond { display: inline-flex; align-items: center; gap: var(--space-3); }
  .range { color: var(--text-muted); font-size: var(--fs-label); }
</style>