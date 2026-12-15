<script lang="ts">
  import { manifestOf, pendingNeeds } from '../catalog';
  import type { EditorState } from '../editor.svelte';
  import { t } from '../i18n';
  import { formModel } from '../options';
  import Field from './Field.svelte';

  let { ed, onClose }: { ed: EditorState; onClose: () => void } = $props();

  const w = $derived(ed.selected);
  const m = $derived(w ? manifestOf(w.type) : undefined);
  const form = $derived(m && w ? formModel(m, w.options) : null);
  const needs = $derived(m && w ? pendingNeeds(m, w.options) : []);
  let advancedOpen = $state(false);
</script>

<section class="inspector" aria-labelledby="inspector-title" id="inspector">
  <div class="head">
    <h2 id="inspector-title" tabindex="-1">{w ? t('inspector.title', { name: ed.nameOf(w) }) : t('inspector.noneTitle')}</h2>
    {#if w}<button type="button" class="btn small close" onclick={onClose}>{t('inspector.close')}</button>{/if}
  </div>

  {#if !w}
    <p class="muted">{ed.page ? t('inspector.noneBody') : t('inspector.noPage')}</p>
  {:else if !m || !form}
    <p class="muted">{t('inspector.unknown', { type: w.type })}</p>
    <div class="actions">
      <button type="button" class="btn small" onclick={() => ed.duplicateSelected()}>{t('inspector.duplicate')}</button>
      <button type="button" class="btn small danger" onclick={() => ed.removeSelected()}>{t('inspector.remove')}</button>
    </div>
  {:else}
    <p class="muted">{t(m.description)}</p>

    {#if needs.length > 0}
      <ul class="needs" aria-label={t('inspector.needs')}>
        {#each needs as n, i (n.kind + i)}
          <li><strong>{t(`badge.${n.kind}`)}.</strong> {t(n.text)}</li>
        {/each}
      </ul>
    {/if}

    {#key w.id}
      <div class="fields">
        {#each form.basic as f (f.schema.key)}
          <Field
            field={f}
            prefix="opt"
            error={ed.fieldErrors[f.schema.key] ?? ''}
            onchange={(v) => ed.setOption(f.schema, v)}
            onreset={() => ed.resetOption(f.schema)}
          />
        {/each}
      </div>

      {#if form.advanced.length > 0}
        <details class="advanced" bind:open={advancedOpen}>
          <summary>{t('inspector.advanced')}</summary>
          <div class="fields">
            {#each form.advanced as f (f.schema.key)}
              <Field
                field={f}
                prefix="opt"
                error={ed.fieldErrors[f.schema.key] ?? ''}
                onchange={(v) => ed.setOption(f.schema, v)}
                onreset={() => ed.resetOption(f.schema)}
              />
            {/each}
          </div>
        </details>
      {/if}
    {/key}

    {#if form.basic.length + form.advanced.length === 0}<p class="muted">{t('inspector.noOptions')}</p>{/if}
    {#if m.note}<p class="muted">{t(m.note)}</p>{/if}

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
  .fields {
    display: grid;
    gap: var(--space-4);
  }
  .muted {
    color: var(--text-muted);
    font-size: 0.8125rem;
  }
  .needs {
    display: grid;
    gap: var(--space-2);
    margin: 0;
    padding: var(--space-3) var(--space-4);
    list-style: none;
    font-size: 0.8125rem;
    border: var(--line);
    border-color: var(--warn);
  }
  .advanced {
    display: grid;
    gap: var(--space-4);
    border-top: var(--line-soft);
    padding-top: var(--space-2);
  }
  .advanced summary {
    min-height: 44px;
    display: flex;
    align-items: center;
    font-weight: 600;
  }
  .advanced[open] summary {
    margin-bottom: var(--space-2);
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
