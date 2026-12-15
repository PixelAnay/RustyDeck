<script lang="ts">
  import type { Snippet } from 'svelte';
  import { t } from '../i18n';

  // One look control: its name, whether it inherits or has its own value, and a Reset that goes back to inherit.
  let {
    label,
    id,
    group = false,
    custom,
    inherited,
    onreset,
    children
  }: { label: string; id: string; group?: boolean; custom: boolean; inherited: string; onreset: () => void; children: Snippet } = $props();
</script>

<div class="row" class:custom role={group ? 'group' : undefined} aria-labelledby={group ? `${id}-lbl` : undefined}>
  <div class="top">
    {#if group}
      <span class="lbl" id={`${id}-lbl`}>{label}</span>
    {:else}
      <label class="lbl" id={`${id}-lbl`} for={id}>{label}</label>
    {/if}
    {#if custom}
      <button type="button" class="reset" aria-label={t('lk.resetFor', { name: label })} onclick={onreset}>{t('lk.reset')}</button>
    {/if}
  </div>
  {@render children()}
  <p class="state" data-custom={custom}>{custom ? t('lk.custom') : t('lk.inherited', { value: inherited })}</p>
</div>

<style>
  .row {
    display: grid;
    gap: var(--space-2);
    min-width: 0;
  }
  .top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
  }
  .lbl {
    font-size: 0.8125rem;
    font-weight: 500;
  }
  .state {
    margin: 0;
    color: var(--text-muted);
    font-size: 0.8125rem;
  }
  .row.custom .state {
    color: var(--text);
  }
  .reset {
    min-height: 44px;
    padding: 0 var(--space-3);
    font: inherit;
    font-size: 0.8125rem;
    color: var(--text-muted);
    background: transparent;
    border: 0;
    border-radius: 0;
    text-decoration: underline;
  }
  .reset:hover {
    color: var(--text);
  }
</style>
