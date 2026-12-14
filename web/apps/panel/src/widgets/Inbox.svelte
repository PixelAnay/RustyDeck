<script lang="ts">
  import type { Inbox, WidgetContext } from '@rustydeck/sdk';
  import { Icon, type IconName } from '@rustydeck/ui';
  import { useStore, useTopic } from './use.svelte';

  let { ctx }: { ctx: WidgetContext<{ label?: string }> } = $props();
  const opts = useStore(ctx.options);
  const size = useStore(ctx.size);
  const topic = useTopic<Inbox>(ctx, () => 'inbox');
  const all = $derived(
    [...(Array.isArray(topic.state.value?.items) ? topic.state.value.items : [])].sort((a, b) => (b.at ?? 0) - (a.at ?? 0))
  );
  const capacity = $derived(Math.max(1, size.value.h * 2 - 1));
  const shown = $derived(all.slice(0, capacity));
  const hidden = $derived(all.length - shown.length);
  const icons: Record<string, IconName> = { info: 'bell', ok: 'check-circle-fill', warn: 'warning-fill', crit: 'warning-circle' };
</script>

<div class="w-label">{opts.value.label ?? ctx.t('widget.inbox.name')}</div>
{#if all.length === 0}
  <div class="w-main"><span class="empty">{ctx.t('widget.inbox.empty')}</span></div>
{:else}
  <ul class="list">
    {#each shown as item (item.id)}
      {@const level = item.level ?? 'info'}
      <li class="item" data-level={level}>
        <span class="mark" title={ctx.t(`widget.inbox.level.${level}`)}><Icon name={icons[level] ?? 'bell'} size={20} /><span class="sr-only">{ctx.t(`widget.inbox.level.${level}`)}</span></span>
        <span class="body"><span class="t">{item.title}</span>{#if item.text}<span class="x">{item.text}</span>{/if}</span>
        {#if item.at}<span class="when">{ctx.fmt.relative(item.at)}</span>{/if}
      </li>
    {/each}
  </ul>
  {#if hidden > 0}<div class="more">{ctx.t('widget.inbox.more', { n: hidden })}</div>{/if}
{/if}

<style>
  .list { list-style: none; margin: 0; padding: 0; flex: 1; min-height: 0; overflow: hidden; display: flex; flex-direction: column; gap: var(--space-3); }
  .item { display: flex; align-items: flex-start; gap: var(--space-3); min-width: 0; }
  .mark { display: inline-flex; margin-top: 1px; color: var(--text-muted); }
  [data-level='ok'] .mark { color: var(--ok); }
  [data-level='warn'] .mark { color: var(--warn); }
  [data-level='crit'] .mark { color: var(--crit); }
  .body { flex: 1; min-width: 0; display: flex; flex-direction: column; }
  .t { font-size: var(--fs-body); font-weight: 500; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .x { font-size: var(--fs-label); color: var(--text-muted); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .when { font-size: var(--fs-micro); color: var(--text-muted); white-space: nowrap; }
  .empty { color: var(--text-muted); font-size: var(--fs-body); }
  .more { font-size: var(--fs-micro); color: var(--text-muted); }
</style>