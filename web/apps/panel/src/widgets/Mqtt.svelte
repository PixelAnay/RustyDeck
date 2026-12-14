<script lang="ts">
  import type { MqttValues, WidgetContext } from '@rustydeck/sdk';
  import './ext.css';
  import { useStore, useTopic } from './use.svelte';

  let { ctx }: { ctx: WidgetContext<{ label?: string; topics?: string; publish?: string }> } = $props();
  const opts = useStore(ctx.options);
  const size = useStore(ctx.size);
  const topic = useTopic<MqttValues>(ctx, () => 'mqtt.values');

  /** One per line: `Label=home/livingroom/temp` or just the MQTT topic. */
  function pairs(v: unknown): Array<{ label: string; key: string }> {
    return (typeof v === 'string' ? v.split(/\r?\n/) : [])
      .map((l) => l.trim())
      .filter(Boolean)
      .map((l) => {
        const i = l.indexOf('=');
        return i >= 0 ? { label: l.slice(0, i).trim(), key: l.slice(i + 1).trim() } : { label: l, key: l };
      })
      .filter((p) => p.key !== '');
  }
  const wanted = $derived(pairs(opts.value.topics));
  /** Buttons: `Label=id`, where id is an entry of `mqtt.publishes` on the PC. The phone never sends a topic or payload. */
  const buttons = $derived(pairs(opts.value.publish).slice(0, 6));
  const rows = $derived(wanted.slice(0, Math.max(1, size.value.h * 2 - (buttons.length > 0 ? 3 : 1))));
  const values = $derived(topic.state.value?.values ?? {});
  const show = (key: string): string => {
    const v = values[key];
    return typeof v === 'string' ? v : ctx.t('common.noData');
  };
  let failed = $state('');
  async function publish(id: string): Promise<void> {
    failed = '';
    const r = await ctx.act('mqtt.publish', { id });
    if (!r.ok) failed = ctx.t('widget.mqtt.failed', { message: r.error?.message ?? '' });
  }
</script>

<div class="w-label">{opts.value.label ?? ctx.t('widget.mqtt.name')}</div>
{#if rows.length === 0 && buttons.length === 0}
  <div class="w-main"><span class="empty">{ctx.t('widget.mqtt.setup')}</span></div>
{:else}
  <ul class="rows">
    {#each rows as r (r.key)}
      <li class="row"><span class="name grow">{r.label}</span><span class="w-value num">{show(r.key)}</span></li>
    {/each}
  </ul>
  {#if buttons.length > 0}
    <div class="btns">
      {#each buttons as b (b.key)}<button class="btn" type="button" title={b.label} onclick={() => publish(b.key)}>{b.label}</button>{/each}
    </div>
  {/if}
{/if}
{#if topic.state.value?.connected === false}<div class="fail" role="status">{topic.state.value.error ?? ctx.t('widget.mqtt.disconnected')}</div>{/if}
{#if failed}<div class="fail" role="status">{failed}</div>{/if}
