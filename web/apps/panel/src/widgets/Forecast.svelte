<script lang="ts">
  import type { WeatherForecast, WidgetContext } from '@rustydeck/sdk';
  import { Icon, type IconName } from '@rustydeck/ui';
  import './ext.css';
  import { useStore, useTopic } from './use.svelte';

  let { ctx }: { ctx: WidgetContext<{ label?: string; units?: string; days?: number }> } = $props();
  const opts = useStore(ctx.options);
  const topic = useTopic<WeatherForecast>(ctx, () => 'weather.forecast');
  const unit = $derived(opts.value.units === 'F' || opts.value.units === 'C' ? opts.value.units : undefined);
  const days = $derived((Array.isArray(topic.state.value?.days) ? topic.state.value.days : []).slice(0, typeof opts.value.days === 'number' && opts.value.days > 0 ? Math.min(7, Math.floor(opts.value.days)) : 5));
  const icons: Record<string, IconName> = { clear: 'sun', partly: 'cloud-sun', cloudy: 'cloud', rain: 'cloud-rain' };
  const weekday = (ms: number | undefined): string => (typeof ms === 'number' ? new Intl.DateTimeFormat(undefined, { weekday: 'short' }).format(ms) : '');
</script>

<div class="w-label">{opts.value.label ?? topic.state.value?.place ?? ctx.t('widget.forecast.name')}</div>
{#if days.length === 0}
  <div class="w-main"><span class="empty">{ctx.t('common.noData')}</span></div>
{:else}
  <ul class="days">
    {#each days as d, i (i)}
      <li class="day">
        <span class="meta">{weekday(d.at)}</span>
        {#if d.condition && d.condition in icons}<span class="mark"><Icon name={icons[d.condition] as IconName} size={24} /><span class="sr-only">{ctx.t(`widget.weather.${d.condition}`)}</span></span>{/if}
        <span class="name num">{typeof d.highC === 'number' ? ctx.fmt.temperature(d.highC, unit) : ctx.t('common.noData')}</span>
        <span class="meta">{typeof d.lowC === 'number' ? ctx.fmt.temperature(d.lowC, unit) : ''}</span>
      </li>
    {/each}
  </ul>
{/if}

<style>
  .days { list-style: none; margin: 0; padding: 0; flex: 1; min-height: 0; display: flex; gap: var(--space-3); justify-content: space-around; align-items: center; overflow: hidden; }
  .day { display: flex; flex-direction: column; align-items: center; gap: var(--space-2); min-width: 0; }
</style>
