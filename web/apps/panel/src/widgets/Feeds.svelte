<script lang="ts">
  import type { FeedsItems, WidgetContext } from '@rustydeck/sdk';
  import './ext.css';
  import { rowsThatFit } from './integrations';
  import LinkRow from './LinkRow.svelte';
  import { useStore, useTopic } from './use.svelte';

  let { ctx }: { ctx: WidgetContext<{ label?: string }> } = $props();
  const opts = useStore(ctx.options);
  const size = useStore(ctx.size);
  const topic = useTopic<FeedsItems>(ctx, () => 'feeds.items');
  // The agent sends newest first with undated items last. The phone never opens a URL the PC sent: a tap asks the agent to open the item by its id.
  const all = $derived(Array.isArray(topic.state.value?.items) ? topic.state.value.items : []);
  const names = $derived(new Map((Array.isArray(topic.state.value?.feeds) ? topic.state.value.feeds : []).map((f) => [f.id, f.title ?? f.id])));
  const shown = $derived(all.slice(0, rowsThatFit(size.value.h, size.value.cellPx)));
  const failing = $derived((Array.isArray(topic.state.value?.feeds) ? topic.state.value.feeds : []).filter((f) => f.ok === false).length);
  const when = (s: string | null | undefined): number | null => {
    const t = s ? Date.parse(s) : NaN;
    return Number.isFinite(t) ? t : null;
  };
</script>

<div class="w-label">{opts.value.label ?? ctx.t('widget.feeds.name')}</div>
{#if all.length === 0}
  <div class="w-main"><span class="empty">{topic.state.value?.ok === false && topic.state.value.error ? topic.state.value.error : ctx.t('widget.feeds.empty')}</span></div>
{:else}
  <ul class="rows">
    {#each shown as i, n (`${i.feed ?? ''}${i.link ?? i.title}${n}`)}
      {@const at = when(i.published)}
      <LinkRow {ctx} topic="feeds.items" id={typeof i.id === 'string' && i.id !== '' ? i.id : null} label={ctx.t('widget.link.open', { title: i.title })}><span class="grow"><span class="name block">{i.title}</span>{#if i.feed && names.get(i.feed)}<span class="sub block">{names.get(i.feed)}</span>{/if}</span>{#if at !== null}<span class="meta">{ctx.fmt.relative(at)}</span>{/if}</LinkRow>
    {/each}
  </ul>
{/if}
{#if failing > 0}<div class="fail" role="status">{ctx.t('widget.feeds.failing', { n: failing })}</div>{/if}

<style>
  .block { display: block; }
</style>
