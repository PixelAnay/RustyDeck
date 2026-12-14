<script lang="ts">
  import type { WidgetContext } from '@rustydeck/sdk';
  import { useStore } from './use.svelte';

  interface Action { id: string; label: string; args?: unknown }
  let { ctx }: { ctx: WidgetContext<{ label?: string; actions?: Action[] }> } = $props();
  const opts = useStore(ctx.options);
  const actions = $derived(Array.isArray(opts.value.actions) ? opts.value.actions.filter((a) => a && typeof a.id === 'string' && typeof a.label === 'string') : []);
  let busy = $state<string | null>(null);
  let failed = $state('');

  async function run(a: Action): Promise<void> {
    if (busy) return;
    busy = a.id;
    failed = '';
    const r = await ctx.act(a.id, a.args);
    busy = null;
    if (!r.ok) failed = ctx.t('widget.actionGrid.failed', { label: a.label, message: r.error?.message ?? '' });
  }
</script>

<div class="w-label">{opts.value.label ?? ctx.t('widget.actionGrid.name')}</div>
<div class="actions">
  {#each actions as a (a.id)}
    <button class="btn" type="button" aria-busy={busy === a.id ? 'true' : 'false'} disabled={busy !== null && busy !== a.id} title={a.label} onclick={() => run(a)}>{a.label}</button>
  {/each}
</div>
{#if failed}<div class="fail" role="status">{failed}</div>{/if}

<style>
  .actions { display: flex; flex-wrap: wrap; gap: var(--space-3); margin-top: var(--space-2); align-content: flex-start; flex: 1 1 auto; min-height: 0; overflow-y: auto; }
  .actions .btn { flex: 1 1 4.5rem; min-width: 0; padding: 0 var(--space-3); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; display: block; }
  .fail { color: var(--text-muted); font-size: var(--fs-label); margin-top: var(--space-3); }
</style>