<script lang="ts">
  import type { RulesState, WidgetContext } from '@rustydeck/sdk';
  import './ext.css';
  import { useStore, useTopic } from './use.svelte';

  let { ctx }: { ctx: WidgetContext<{ label?: string }> } = $props();
  const opts = useStore(ctx.options);
  const size = useStore(ctx.size);
  const topic = useTopic<RulesState>(ctx, () => 'rules.state');
  const rules = $derived(Array.isArray(topic.state.value?.rules) ? topic.state.value.rules : []);
  const until = $derived(typeof topic.state.value?.pausedUntil === 'number' ? topic.state.value.pausedUntil : null);
  const errors = $derived((topic.state.value?.errors ?? {}) as Record<string, string>);
  const paused = $derived(topic.state.value?.paused === true);
  const shown = $derived(rules.slice(0, Math.max(1, size.value.h * 2 - (paused ? 2 : 1))));
  const status = (r: { enabled?: boolean; active?: boolean; pending?: boolean }): string =>
    r.enabled === false ? 'widget.rules.off' : r.active ? 'widget.rules.active' : r.pending ? 'widget.rules.pending' : 'widget.rules.waiting';
</script>

<div class="w-label">{opts.value.label ?? ctx.t('widget.rules.name')}</div>
{#if paused}
  <div class="meta" role="status">{until !== null ? ctx.t('widget.rules.pausedUntil', { time: ctx.fmt.time(until) }) : ctx.t('widget.rules.paused')}</div>
{/if}
{#if rules.length === 0}
  <div class="w-main"><span class="empty">{ctx.t('widget.rules.empty')}</span></div>
{:else}
  <ul class="rows">
    {#each shown as r (r.id)}
      <li class="row stack">
        <span class="row"><span class="name grow">{r.name}</span><span class="meta">{ctx.t(status(r))}</span></span>
        {#if errors[r.id]}<span class="sub" role="status">{ctx.t('widget.rules.failed', { message: errors[r.id] })}</span>{:else if r.sentence}<span class="sub">{r.sentence}</span>{/if}
        {#if typeof r.lastFiredMs === 'number'}<span class="sub">{ctx.t('widget.rules.lastFired', { time: ctx.fmt.relative(r.lastFiredMs) })}</span>{/if}
      </li>
    {/each}
  </ul>
  {#if rules.length > shown.length}<div class="more">{ctx.t('widget.rules.more', { n: rules.length - shown.length })}</div>{/if}
{/if}
