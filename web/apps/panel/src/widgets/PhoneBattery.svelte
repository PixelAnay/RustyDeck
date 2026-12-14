<script lang="ts">
  import type { BatteryInfo, WidgetContext } from '@rustydeck/sdk';
  import './ext.css';
  import { useStore } from './use.svelte';

  let { ctx }: { ctx: WidgetContext<{ label?: string; lowAt?: number }> } = $props();
  const opts = useStore(ctx.options);
  let info = $state<BatteryInfo | null>(null);
  function read(): void {
    try {
      const raw = ctx.bridge?.battery() as unknown;
      info = typeof raw === 'string' ? (JSON.parse(raw) as BatteryInfo) : ((raw as BatteryInfo | undefined) ?? null);
    } catch {
      info = null;
    }
  }
  // The phone has no battery topic, so poll the bridge once a minute and when the panel comes back to the front.
  $effect(() => {
    if (!ctx.bridge) return;
    read();
    const id = setInterval(read, 60_000);
    const vis = (): void => {
      if (!document.hidden) read();
    };
    document.addEventListener('visibilitychange', vis);
    return () => {
      clearInterval(id);
      document.removeEventListener('visibilitychange', vis);
    };
  });
  const level = $derived(typeof info?.level === 'number' ? Math.round(info.level) : null);
  const low = $derived(level !== null && level <= (typeof opts.value.lowAt === 'number' ? opts.value.lowAt : 15) && info?.charging !== true);
  $effect(() => ctx.attention(low));
</script>

<div class="w-label">{opts.value.label ?? ctx.t('widget.phoneBattery.name')}</div>
<div class="w-main">
  {#if !ctx.bridge}
    <span class="w-nodata">{ctx.t('widget.phoneBattery.phoneOnly')}</span>
  {:else if level === null}
    <span class="w-nodata">{'\u2002'}{ctx.t('common.noData')}</span>
  {:else}
    <span class="w-hero num">{level}</span><span class="unit">%</span>
  {/if}
</div>
{#if level !== null}
  <div class="bar" role="img" aria-label="{level} %"><span style="width: {level}%"></span></div>
  <div class="meta">{ctx.t(info?.charging ? 'widget.phoneBattery.charging' : low ? 'widget.phoneBattery.low' : 'widget.phoneBattery.onBattery')}</div>
{/if}
