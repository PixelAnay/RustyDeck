<script lang="ts">
  import type { EditorState } from '../editor.svelte';
  import type { Manifest } from '../catalog';
  import type { EWidget } from '../layout';
  import { t } from '../i18n';
  import { formModel } from '../options';
  import Field from './Field.svelte';

  // The option form of one widget, shared by the Inspector and the widget list. The widget must be the selected one,
  // because the editor state applies edits to the selection.
  let { ed, w, m, prefix }: { ed: EditorState; w: EWidget; m: Manifest; prefix: string } = $props();

  const form = $derived(formModel(m, w.options));
  let advancedOpen = $state(false);
</script>

<div class="fields">
  {#each form.basic as f (f.schema.key)}
    <Field
      field={f}
      {prefix}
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
          {prefix}
          error={ed.fieldErrors[f.schema.key] ?? ''}
          onchange={(v) => ed.setOption(f.schema, v)}
          onreset={() => ed.resetOption(f.schema)}
        />
      {/each}
    </div>
  </details>
{/if}

{#if form.basic.length + form.advanced.length === 0}<p class="muted">{t('inspector.noOptions')}</p>{/if}
{#if m.note}<p class="muted">{t(m.note)}</p>{/if}

<style>
  .fields {
    display: grid;
    gap: var(--space-4);
  }
  .muted {
    color: var(--text-muted);
    font-size: 0.8125rem;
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
</style>
