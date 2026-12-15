<script lang="ts">
  import { onDestroy } from 'svelte';
  import { agent } from '../agent.svelte';
  import { manifestOf } from '../catalog';
  import type { EditorState } from '../editor.svelte';
  import { t } from '../i18n';
  import { LookState } from '../look.svelte';
  import LookForm from './LookForm.svelte';
  import NeedsInfo from './NeedsInfo.svelte';
  import OptionsForm from './OptionsForm.svelte';

  let { ed, onClose }: { ed: EditorState; onClose: () => void } = $props();

  const w = $derived(ed.selected);
  const m = $derived(w ? manifestOf(w.type) : undefined);

  type Tab = 'options' | 'look';
  const tabs: readonly { id: Tab; label: 'lk.tab.options' | 'lk.tab.look' }[] = [
    { id: 'options', label: 'lk.tab.options' },
    { id: 'look', label: 'lk.tab.look' }
  ];
  let tab = $state<Tab>('options');

  // One look state per data source (live agent or demo). It loads the first time the Look tab opens.
  const look = $derived(new LookState(agent.api));
  $effect(() => {
    if (tab === 'look') look.ensureLoaded();
    return () => void look.flush();
  });
  onDestroy(() => void look.flush());

  function onTabKey(event: KeyboardEvent): void {
    const i = tabs.findIndex((x) => x.id === tab);
    let next = i;
    if (event.key === 'ArrowRight') next = (i + 1) % tabs.length;
    else if (event.key === 'ArrowLeft') next = (i - 1 + tabs.length) % tabs.length;
    else if (event.key === 'Home') next = 0;
    else if (event.key === 'End') next = tabs.length - 1;
    else return;
    event.preventDefault();
    const target = tabs[next];
    if (!target) return;
    tab = target.id;
    queueMicrotask(() => document.getElementById(`insp-tab-${target.id}`)?.focus());
  }
</script>

<section class="inspector" aria-labelledby="inspector-title" id="inspector">
  <div class="head">
    <h2 id="inspector-title" tabindex="-1">{w ? t('inspector.title', { name: ed.nameOf(w) }) : t('inspector.noneTitle')}</h2>
    {#if w}<button type="button" class="btn small close" onclick={onClose}>{t('inspector.close')}</button>{/if}
  </div>

  {#if !w}
    <p class="muted">{ed.page ? t('inspector.noneBody') : t('inspector.noPage')}</p>
  {:else if !m}
    <p class="muted">{t('inspector.unknown', { type: w.type })}</p>
    <div class="actions">
      <button type="button" class="btn small" onclick={() => ed.duplicateSelected()}>{t('inspector.duplicate')}</button>
      <button type="button" class="btn small danger" onclick={() => ed.removeSelected()}>{t('inspector.remove')}</button>
    </div>
  {:else}
    <div class="tabs" role="tablist" aria-label={t('lk.tabs')} tabindex="-1" onkeydown={onTabKey}>
      {#each tabs as item (item.id)}
        <button
          type="button"
          role="tab"
          id={`insp-tab-${item.id}`}
          aria-selected={tab === item.id}
          aria-controls={`insp-panel-${item.id}`}
          tabindex={tab === item.id ? 0 : -1}
          onclick={() => (tab = item.id)}>{t(item.label)}</button
        >
      {/each}
    </div>

    <div role="tabpanel" id={`insp-panel-${tab}`} aria-labelledby={`insp-tab-${tab}`} class="panel">
      {#if tab === 'options'}
        <p class="muted">{t(m.description)}</p>

        <NeedsInfo {m} options={w.options} />

        {#key w.id}
          <OptionsForm {ed} {w} {m} prefix="opt" />
        {/key}
      {:else if ed.page}
        {#key w.id}
          <LookForm {look} pageId={ed.page.id} widgetId={w.id} />
        {/key}
      {/if}
    </div>
    <div class="actions">
      <button type="button" class="btn small" onclick={() => ed.duplicateSelected()}>{t('inspector.duplicate')}</button>
      <button type="button" class="btn small danger" onclick={() => ed.removeSelected()}>{t('inspector.remove')}</button>
    </div>
  {/if}
</section>

<style>
  .inspector {
    display: grid;
    gap: var(--space-4);
    align-content: start;
    min-width: 0;
  }
  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    padding-bottom: var(--space-3);
    border-bottom: var(--line-soft);
  }
  h2 {
    font-size: 0.9375rem;
  }
  h2:focus {
    outline: none;
  }
  .panel {
    display: grid;
    gap: var(--space-4);
    min-width: 0;
  }
  .close {
    display: none;
  }
  .muted {
    color: var(--text-muted);
    font-size: 0.8125rem;
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
    padding-top: var(--space-3);
    border-top: var(--line-soft);
  }
  .btn.small {
    padding: 0 var(--space-4);
  }
  .danger {
    color: var(--crit);
    border-color: var(--crit);
  }
  .tabs button {
    flex: 1;
  }
</style>
