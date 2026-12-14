<script lang="ts">
  import { Toast } from '@rustydeck/ui';
  import type { ToastItem } from './overlays';

  let { items, closeLabel, openLabel, ondismiss, onopen }: {
    items: ToastItem[];
    closeLabel: string;
    openLabel: string;
    ondismiss: (id: number) => void;
    onopen: (page: string, id: number) => void;
  } = $props();
</script>

{#if items.length > 0}
  <div class="toasts">
    {#each items as n (n.id)}
      <div class="one">
        <Toast kind={n.kind} text={n.text ? `${n.title}: ${n.text}` : n.title} {closeLabel} onclose={() => ondismiss(n.id)} />
        {#if n.page}<button class="btn quiet open" type="button" onclick={() => onopen(n.page as string, n.id)}>{openLabel}</button>{/if}
      </div>
    {/each}
  </div>
{/if}

<style>
  .toasts { position: absolute; top: var(--edge); inset-inline: var(--edge); z-index: 30; display: flex; flex-direction: column; gap: var(--space-2); pointer-events: none; }
  .one { pointer-events: auto; display: flex; flex-direction: column; align-items: flex-end; gap: var(--space-1); }
  .one :global(.toast) { align-self: stretch; }
  .open { background: var(--surface-raised); border: 1px solid var(--border); }
</style>
