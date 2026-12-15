<script lang="ts">
  import { tick } from 'svelte';
  import type { EditorState } from '../editor.svelte';
  import { t } from '../i18n';
  import { widgetRows } from '../widget-list';
  import NeedsInfo from './NeedsInfo.svelte';
  import OptionsForm from './OptionsForm.svelte';

  let { ed }: { ed: EditorState } = $props();

  const rows = $derived(widgetRows(ed.page?.widgets ?? [], (w) => ed.nameOf(w)));
  const byId = $derived(new Map((ed.page?.widgets ?? []).map((w) => [w.id, w])));

  // One entry is open at a time. The selection opens it; closing an entry keeps the selection.
  let openId = $state<string | null>(null);
  let root: HTMLElement | undefined;

  $effect(() => {
    const id = ed.selectedId;
    openId = id;
    if (id === null) return;
    void tick().then(() => {
      const el = root?.querySelector<HTMLElement>(`[data-lw-id="${CSS.escape(id)}"]`);
      el?.scrollIntoView?.({ block: 'nearest' });
    });
  });

  function toggle(id: string): void {
    if (openId === id) {
      openId = null;
      return;
    }
    openId = id;
    ed.select(id);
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
        {@const w = byId.get(row.id)}
        {@const open = openId === row.id}
        <li class="entry" data-lw-id={row.id} data-selected={ed.selectedId === row.id} data-open={open}>
          <h3>
            <button type="button" class="head" aria-expanded={open} aria-controls="lw-panel-{row.id}" onclick={() => toggle(row.id)}>
              <svg class="chev" viewBox="0 0 10 10" aria-hidden="true" focusable="false"><path d="M3 1l4 4-4 4" fill="none" stroke="currentColor" stroke-width="1.5" /></svg>
              <span class="text">
                <span class="name">{row.name}</span>
                <span class="hint">{row.hint}</span>
              </span>
            </button>
          </h3>
          {#if open && w}
            <div class="panel" id="lw-panel-{row.id}">
              {#if row.manifest}
                <NeedsInfo m={row.manifest} options={w.options} />
                <OptionsForm {ed} {w} m={row.manifest} prefix="lw-{row.id}" />
              {:else}
                <p class="muted">{t('inspector.unknown', { type: w.type })}</p>
              {/if}
              <div class="actions">
                <button type="button" class="btn small" onclick={() => ed.requestFocus(row.id)}>{t('lw.show')}</button>
                <button type="button" class="btn small" onclick={() => ed.duplicateSelected()}>{t('inspector.duplicate')}</button>
                <button type="button" class="btn small danger" onclick={() => ed.removeSelected()}>{t('inspector.remove')}</button>
              </div>
            </div>
          {/if}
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
  h3 {
    margin: 0;
    font-size: inherit;
  }
  .rows {
    display: grid;
    margin: 0;
    padding: 0;
    list-style: none;
    border-top: var(--line-soft);
  }
  .entry {
    border-bottom: var(--line-soft);
    border-inline-start: 2px solid transparent;
    padding-inline-start: var(--space-2);
  }
  .entry[data-selected='true'] {
    border-inline-start-color: var(--accent);
  }
  .head {
    display: flex;
    align-items: center;
    gap: var(--space-3);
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
  .head:hover {
    background: var(--surface-raised);
  }
  .chev {
    flex: none;
    width: 0.75rem;
    height: 0.75rem;
    color: var(--text-muted);
  }
  [data-open='true'] .chev {
    transform: rotate(90deg);
  }
  .text {
    display: grid;
    min-width: 0;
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
  .panel {
    display: grid;
    gap: var(--space-4);
    padding: var(--space-2) 0 var(--space-4);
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
  .none {
    display: grid;
    gap: var(--space-2);
    padding: var(--space-3) 0;
    border-top: var(--line-soft);
    border-bottom: var(--line-soft);
  }
</style>
