<script lang="ts">
  // Approval requests from AI tools, above every page (BLUEPRINT.md 12.4). Loaded the first time a request is pending.
  import type { ApprovalRequest } from '@rustydeck/sdk';
  import { writable } from '@rustydeck/sdk';
  import ApprovalCards from '../widgets/ApprovalCards.svelte';
  import { createWidgetContext, type PanelDeps } from '../widgets/context';
  import { phoneOf } from './phone';

  let { deps, items }: { deps: PanelDeps; items: ApprovalRequest[] } = $props();
  const ctx = createWidgetContext(deps, 'approvals-overlay', writable({}), writable({ w: 12, h: 4, cellPx: 64, orientation: 'landscape' as const }));
  const phone = phoneOf(deps.bridge);

  // A request that arrives while the screen is dark lights it up and buzzes once. Each request does this only the first time.
  const known = new Set<string>();
  $effect(() => {
    const fresh = items.filter((i) => !known.has(i.id));
    for (const i of fresh) known.add(i.id);
    if (fresh.length > 0) {
      phone.wake();
      phone.vibrate([120, 80, 120]);
    }
  });
</script>

<div class="sheet" role="region" aria-label={ctx.t('widget.approvals.name')}>
  <ApprovalCards {ctx} {items} limit={3} />
</div>

<style>
  .sheet { position: absolute; inset-inline: var(--edge); bottom: var(--edge); z-index: 40; max-height: 70%; overflow: auto; display: flex; flex-direction: column; gap: var(--space-3);
    padding: var(--space-4); background: var(--surface-raised); border: 1px solid var(--border); border-radius: var(--radius-sheet); }
  .sheet :global(.rows) { flex: none; overflow: visible; }
</style>

