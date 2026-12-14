<script lang="ts">
  import type { Snippet } from 'svelte';
  import { t } from './i18n';

  // pending marks a section whose feature is not built yet, so the page says so (antislop R-26, R-38).
  let {
    title,
    body,
    pending = false,
    top = false,
    children
  }: { title: string; body: string; pending?: boolean; top?: boolean; children?: Snippet } = $props();
</script>

<div class="empty">
  <svelte:element this={top ? 'h1' : 'h2'}>{title}</svelte:element>
  <p>{body}</p>
  {#if pending}<p class="pending">{t('state.notBuilt')}</p>{/if}
  {#if children}{@render children()}{/if}
</div>

<style>
  .empty {
    display: grid;
    gap: var(--space-3);
    justify-items: start;
    padding: var(--space-6);
    background: var(--surface);
    border: 1px dashed var(--border-strong);
    border-radius: var(--radius-card);
  }
  h1 {
    font-size: 1.25rem;
  }
  p {
    color: var(--text-muted);
    max-width: 60ch;
  }
  .pending {
    color: var(--text);
    font-size: 0.8125rem;
    font-weight: 500;
    padding: 0 var(--space-3);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-chip);
  }
</style>
