<script lang="ts">
  import type { HaEntities, WidgetContext } from '@rustydeck/sdk';
  import './ext.css';
  import { parseList } from './sandbox';
  import { useStore, useTopic } from './use.svelte';

  let { ctx }: { ctx: WidgetContext<{ label?: string; entities?: string }> } = $props();
  const opts = useStore(ctx.options);
  const size = useStore(ctx.size);
  const topic = useTopic<HaEntities>(ctx, () => 'ha.entities');
  // The agent lists only the entities set up on the PC. This option narrows the list for one widget.
  const wanted = $derived(parseList(opts.value.entities));
  const all = $derived(Array.isArray(topic.state.value?.entities) ? topic.state.value.entities : []);
  const rows = $derived.by(() => {
    const list = wanted.length > 0 ? wanted.map((id) => all.find((e) => e.id === id)).filter((e): e is NonNullable<typeof e> => !!e) : all;
    return list.slice(0, Math.max(1, Math.floor((size.value.h * size.value.cellPx - 36) / 52)));
  });
  let failed = $state('');
  async function toggle(entityId: string): Promise<void> {
    failed = '';
    const r = await ctx.act('ha.toggle', { entity_id: entityId, mode: 'toggle' });
    if (!r.ok) failed = ctx.t('widget.homeAssistant.failed', { message: r.error?.message ?? '' });
  }
  const unavailable = (s: string): boolean => s === 'unavailable' || s === 'unknown';
</script>

<div class="w-label">{opts.value.label ?? ctx.t('widget.homeAssistant.name')}</div>
{#if topic.state.value?.ok === false && topic.state.value.error}
  <div class="w-main"><span class="empty">{topic.state.value.error}</span></div>
{:else if rows.length === 0}
  <div class="w-main"><span class="empty">{ctx.t('widget.homeAssistant.empty')}</span></div>
{:else}
  <ul class="rows">
    {#each rows as e (e.id)}
      <li class="row">
        <span class="name grow">{e.name}</span>
        {#if e.can_toggle && !unavailable(e.state)}
          <button class="btn" type="button" aria-pressed={e.on ? 'true' : 'false'} aria-label={ctx.t('widget.homeAssistant.toggle', { name: e.name })} onclick={() => toggle(e.id)}>{ctx.t(e.on ? 'widget.homeAssistant.on' : 'widget.homeAssistant.off')}</button>
        {:else}
          <span class="meta">{unavailable(e.state) ? ctx.t('widget.homeAssistant.unavailable') : `${e.state}${e.unit ? ` ${e.unit}` : ''}`}</span>
        {/if}
      </li>
    {/each}
  </ul>
{/if}
{#if failed}<div class="fail" role="status">{failed}</div>{/if}
