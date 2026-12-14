<script lang="ts">
  import type { WidgetContext } from '@rustydeck/sdk';
  import ScaleLine from './ScaleLine.svelte';
  import { useTopic } from './use.svelte';
  import { defaultLabel, formatField, fraction, levelOf, numberAt, rangeOf, splitUnit } from './metrics';

  // eslint-disable-next-line @typescript-eslint/no-explicit-any -- the parent passes its own option type; a meter does not read it
  let { ctx, item }: { ctx: WidgetContext<any>; item: { topic: string; field?: string; label?: string } & Record<string, unknown> } = $props();
  const field = $derived(item.field ?? 'usage');
  const topic = useTopic<Record<string, unknown>>(ctx, () => item.topic);
  const value = $derived(numberAt(topic.state.value, field));
  const parts = $derived(value === null ? null : splitUnit(formatField(ctx.fmt, field, value)));
  const frac = $derived(fraction(value, rangeOf(field, item)));
  const level = $derived(levelOf(value, item));
</script>

<div class="meter">
  <div class="head">
    <span class="w-label name">{item.label ?? defaultLabel(ctx.t, item.topic)}</span>
    <span class="read num" data-level={level}>
      {#if parts}{parts[0]}{#if parts[1]}<span class="unit">{parts[1]}</span>{/if}{:else}<span class="w-nodata">{ctx.t('common.noData')}</span>{/if}
    </span>
  </div>
  <ScaleLine {frac} mode="fill" />
</div>

<style>
  .meter { display: flex; flex-direction: column; gap: var(--space-2); min-width: 0; }
  .head { display: flex; justify-content: space-between; align-items: baseline; gap: var(--space-3); }
  .name { min-width: 0; }
  .read { font-size: var(--fs-value); font-weight: 500; white-space: nowrap; }
  [data-level='warn'] { color: var(--warn); }
  [data-level='crit'] { color: var(--crit); }
</style>