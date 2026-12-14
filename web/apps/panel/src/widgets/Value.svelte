<script lang="ts">
  import type { PushValue, WidgetContext } from '@rustydeck/sdk';
  import { useStore, useTopic } from './use.svelte';

  let { ctx }: { ctx: WidgetContext<{ key?: string; label?: string; unit?: string }> } = $props();
  const opts = useStore(ctx.options);
  const topic = useTopic<PushValue>(ctx, () => (opts.value.key ? `push.${opts.value.key}` : null));
  const pushed = $derived(topic.state.value);
  const raw = $derived(pushed?.value ?? null);
  const text = $derived(raw === null ? null : typeof raw === 'number' ? ctx.fmt.number(raw) : String(raw));
  const unit = $derived(opts.value.unit ?? pushed?.unit ?? '');
  const label = $derived(opts.value.label ?? pushed?.label ?? opts.value.key ?? '');
</script>

<div class="w-label">{label}</div>
<div class="w-main">
  {#if text === null}
    <span class="w-nodata">{'\u2002'}{ctx.t('common.noData')}</span>
  {:else}
    <span class="w-hero num">{text}</span>{#if unit}<span class="unit">{unit}</span>{/if}
  {/if}
</div>