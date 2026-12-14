<script lang="ts">
  import type { Approvals, WidgetContext } from '@rustydeck/sdk';
  import './ext.css';
  import ApprovalCards from './ApprovalCards.svelte';
  import { useStore, useTopic } from './use.svelte';

  let { ctx }: { ctx: WidgetContext<{ label?: string }> } = $props();
  const opts = useStore(ctx.options);
  const size = useStore(ctx.size);
  const topic = useTopic<Approvals>(ctx, () => 'approvals');
  const items = $derived(Array.isArray(topic.state.value?.pending) ? topic.state.value.pending : []);
</script>

<div class="w-label">{opts.value.label ?? ctx.t('widget.approvals.name')}</div>
{#if items.length === 0}
  <div class="w-main"><span class="empty">{ctx.t('widget.approvals.empty')}</span></div>
{:else}
  <ApprovalCards {ctx} {items} limit={Math.max(1, Math.floor(size.value.h / 2))} />
{/if}
