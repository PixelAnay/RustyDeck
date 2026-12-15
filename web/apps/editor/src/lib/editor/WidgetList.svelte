<script lang="ts">
  import { tick } from 'svelte';
  import type { EditorState } from '../editor.svelte';
  import { t } from '../i18n';
  import { widgetRows } from '../widget-list';
  import NeedsInfo from './NeedsInfo.svelte';

  let { ed }: { ed: EditorState } = $props();

  const rows = $derived(widgetRows(ed.page?.widgets ?? [], (w) => ed.nameOf(w)));
  const byId = $derived(new Map((ed.page?.widgets ?? []).map((w) => [w.id, w])));
  let root: HTMLElement | undefined;

  // A selection made on the canvas scrolls its row into view.
  $effect(() => {
    const id = ed.selectedId;
    if (id === null) return;
    void tick().then(() => {
      root?.querySelector<HTMLElement>(`[data-lw-id="${CSS.escape(id)}"]`)?.scrollIntoView?.({ block: 'nearest' });
    });
  });

  function select(id: string): void {
    ed.select(id);
  }

  function duplicate(id: string): void {
    ed.select(id);
    ed.duplicateSelected();
  }

  function remove(id: string): void {
    ed.select(id);
    ed.removeSelected();
  }
</script>

<section class="wlist" aria-labelledby="lw-title" bind:this={root}>
  <h2 id="lw-title">{t('lw.title')}</h2>

  {#if rows.length === 0}
    <div class="none" role="status">
      <p class="strong">{t('lw.empty.title')}</p>
      <p class="muted">{ed.page ? t('lw.empty.body') : t('catalog.noPage')}</p>
    </div>
  {:else}
    <ul class="rows">
      {#each rows as row (row.id)}
        <li class="entry" data-lw-id={row.id} data-selected={ed.selectedId === row.id}>
          <button type="button" class="pick" aria-pressed={ed.selectedId === row.id} onclick={() => select(row.id)}>
            <span class="name">{row.name}</span>
            <span class="hint">{row.hint}</span>
          </button>
          {#if row.manifest}<NeedsInfo m={row.manifest} options={byId.get(row.id)?.options} />{/if}
          <div class="acts">
            <button type="button" class="btn small" aria-label={t('lw.duplicateNamed', { name: row.name })} onclick={() => duplicate(row.id)}>{t('inspector.duplicate')}</button>
            <button type="button" class="btn small danger" aria-label={t('lw.removeNamed', { name: row.name })} onclick={() => remove(row.id)}>{t('inspector.remove')}</button>
          </div>
        </li>
      {/each}
    </ul>
  {/if}
</section>

<style>
  .wlist {
    display: grid;
    gap: var(--space-3);
  }
  h2 {
    font-size: 0.75rem;
    font-weight: 600;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--text-muted);
  }
  .rows {
    display: grid;
    margin: 0;
    padding: 0;
    list-style: none;
    border-top: var(--line-soft);
  }
  .entry {
    display: grid;
    gap: var(--space-1);
    padding: var(--space-1) 0 var(--space-2) var(--space-2);
    border-bottom: var(--line-soft);
    border-inline-start: 2px solid transparent;
  }
  .entry[data-selected='true'] {
    border-inline-start-color: var(--accent);
  }
  .pick {
    display: grid;
    width: 100%;
    min-height: 44px;
    padding: var(--space-2) 0;
    font: inherit;
    text-align: start;
    color: var(--text);
    background: transparent;
    border: 0;
    border-radius: 0;
  }
  .pick:hover {
    background: var(--surface-raised);
  }
  .name {
    font-weight: 600;
    overflow-wrap: anywhere;
  }
  .hint,
  .muted {
    color: var(--text-muted);
    font-size: 0.8125rem;
  }
  .strong {
    font-weight: 600;
  }
  .acts {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }
  .btn.small {
    padding: 0 var(--space-4);
  }
  .danger {
    color: var(--crit);
    border-color: var(--crit);
  }
  .none {
    display: grid;
    gap: var(--space-2);
    padding: var(--space-3) 0;
    border-top: var(--line-soft);
    border-bottom: var(--line-soft);
  }
</style>
