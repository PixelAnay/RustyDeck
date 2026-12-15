<script lang="ts">
  import type { GithubState, WidgetContext } from '@rustydeck/sdk';
  import { Icon, type IconName } from '@rustydeck/ui';
  import './ext.css';
  import { githubRows, rowsThatFit } from './integrations';
  import LinkRow from './LinkRow.svelte';
  import { useStore, useTopic } from './use.svelte';

  let { ctx }: { ctx: WidgetContext<{ label?: string }> } = $props();
  const opts = useStore(ctx.options);
  const size = useStore(ctx.size);
  const topic = useTopic<GithubState>(ctx, () => 'github.state');
  const all = $derived(githubRows(topic.state.value));
  const shown = $derived(all.slice(0, rowsThatFit(size.value.h, size.value.cellPx)));
  const icons: Record<string, IconName> = { info: 'bell', ok: 'check-circle-fill', warn: 'warning-fill', crit: 'warning-circle' };
  // A failing build surfaces the page dot. Passing and running builds do not.
  $effect(() => ctx.attention(all.some((i) => i.kind === 'ci' && i.level === 'crit')));
</script>

<div class="w-label">{opts.value.label ?? ctx.t('widget.github.name')}</div>
{#if all.length === 0}
  <div class="w-main"><span class="empty">{topic.state.value?.ok === false && topic.state.value.error ? topic.state.value.error : ctx.t('widget.github.empty')}</span></div>
{:else}
  <ul class="rows">
    {#each shown as i (i.id)}
      <LinkRow {ctx} topic="github.state" id={i.linkId} level={i.level} label={ctx.t('widget.link.open', { title: i.title })}>
        <span class="mark" data-level={i.level}><Icon name={icons[i.level] ?? 'bell'} size={20} /><span class="sr-only">{ctx.t(`widget.inbox.level.${i.level}`)}</span></span>
        <span class="grow"><span class="name block">{i.title}</span><span class="sub block">{ctx.t(`widget.github.${i.kind}`)} - {i.sub}</span></span>
        {#if i.at !== null}<span class="meta">{ctx.fmt.relative(i.at)}</span>{/if}
      </LinkRow>
    {/each}
  </ul>
  {#if all.length > shown.length}<div class="more">{ctx.t('widget.inbox.more', { n: all.length - shown.length })}</div>{/if}
{/if}
{#if topic.state.value?.ok && topic.state.value.error}<div class="fail" role="status">{topic.state.value.error}</div>{/if}

<style>
  .block { display: block; }
</style>
