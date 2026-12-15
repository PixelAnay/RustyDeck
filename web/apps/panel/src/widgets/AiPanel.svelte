<script lang="ts">
  import type { WidgetContext } from '@rustydeck/sdk';
  import './ext.css';
  import { aiQuota, aiRows, type AiPlugin } from './ai';
  import { useStore, useTopic } from './use.svelte';

  let { ctx, plugin }: { ctx: WidgetContext<{ label?: string }>; plugin: AiPlugin } = $props();
  const opts = useStore(ctx.options);
  const size = useStore(ctx.size);
  const sessions = useTopic<unknown>(ctx, () => `plugin.${plugin}.sessions`);
  // The quota is a second, optional topic: when it is unavailable the sessions still show.
  const quotaTopic = useTopic<unknown>(ctx, () => `plugin.${plugin}.quota`);
  const rows = $derived(aiRows(sessions.state.value));
  const shown = $derived(rows.slice(0, Math.max(1, size.value.h * 2 - 2)));
  const quota = $derived(aiQuota(plugin, quotaTopic.state.value));
  const waiting = $derived(rows.some((r) => r.status === 'waiting'));
  $effect(() => ctx.attention(waiting));
  const title = $derived(opts.value.label ?? ctx.t(plugin === 'ai-codex' ? 'widget.aiCodex.name' : 'widget.aiClaudeCode.name'));
  const quotaText = $derived.by(() => {
    if (!quota) return '';
    if (quota.percent !== null) return ctx.t(quota.estimate ? 'widget.ai.quotaEstimate' : 'widget.ai.quota', { pct: Math.round(quota.percent), hours: quota.hours ?? '' });
    return quota.tokens !== null ? ctx.t('widget.ai.tokens', { n: ctx.fmt.number(quota.tokens, 0), hours: quota.hours ?? '' }) : '';
  });
</script>

<div class="w-label">{title}</div>
{#if rows.length === 0}
  <div class="w-main"><span class="empty">{ctx.t('widget.ai.empty')}</span></div>
{:else}
  <ul class="rows">
    {#each shown as r (r.id)}
      <li class="row" data-status={r.status ?? 'idle'}>
        <span class="grow">
          <span class="name block">{r.project}</span>
          <span class="sub block">{[r.model, r.status === 'tool' && r.lastTool ? ctx.t('widget.ai.usingTool', { tool: r.lastTool }) : null].filter(Boolean).join(' - ')}</span>
        </span>
        {#if r.status}<span class="chip" data-on={r.status === 'waiting' || r.status === 'working' ? 'true' : 'false'}>{ctx.t(`widget.ai.status.${r.status}`)}</span>{/if}
        {#if r.updatedMs !== null}<span class="meta">{ctx.fmt.relative(r.updatedMs)}</span>{/if}
      </li>
    {/each}
  </ul>
  {#if rows.length > shown.length}<div class="more">{ctx.t('widget.inbox.more', { n: rows.length - shown.length })}</div>{/if}
{/if}
{#if quotaText}
  <div class="quota">
    {#if quota && quota.percent !== null}<div class="bar" role="img" aria-label={quotaText}><span style="width: {quota.percent}%"></span></div>{/if}
    <div class="sub">{quotaText}</div>
  </div>
{/if}

<style>
  .block { display: block; }
  .quota { display: flex; flex-direction: column; gap: var(--space-2); }
</style>