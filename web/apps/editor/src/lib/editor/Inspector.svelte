<script lang="ts">
  import { manifestOf } from '../catalog';
  import type { EditorState } from '../editor.svelte';
  import { t } from '../i18n';
  import NeedsInfo from './NeedsInfo.svelte';
  import OptionsForm from './OptionsForm.svelte';

  let { ed, onClose }: { ed: EditorState; onClose: () => void } = $props();

  const w = $derived(ed.selected);
  const m = $derived(w ? manifestOf(w.type) : undefined);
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
    <p class="muted">{t(m.description)}</p>

    <NeedsInfo {m} options={w.options} />

    {#key w.id}
      <OptionsForm {ed} {w} {m} prefix="opt" />
    {/key}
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
</style>
