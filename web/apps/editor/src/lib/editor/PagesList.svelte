<script lang="ts">
  import type { EditorState } from '../editor.svelte';
  import { t } from '../i18n';
  import { allTemplates } from '../templates';

  let { ed }: { ed: EditorState } = $props();

  const current = $derived(ed.page);
  const index = $derived(current ? ed.doc.pages.findIndex((p) => p.id === current.id) : -1);
  const last = $derived(ed.doc.pages.length - 1);
  let adding = $state(false);

  function add(id: string, title: string): void {
    ed.addPageFromTemplate(id, title);
    adding = false;
  }
</script>

<section class="pages" aria-labelledby="pages-title">
  <h2 id="pages-title">{t('pages.title')}</h2>

  {#if ed.doc.pages.length === 0}
    <p class="muted" role="status">{t('pages.empty')}</p>
  {:else}
    <ul class="list" aria-label={t('pages.title')}>
      {#each ed.doc.pages as p (p.id)}
        <li>
          <button type="button" class="page" aria-current={current?.id === p.id ? 'page' : undefined} onclick={() => ed.selectPage(p.id)}>
            <span class="title">{p.title}</span>
            {#if p.hidden}<span class="tag">{t('pages.hiddenTag')}</span>{/if}
            <span class="count">{t('pages.widgetCount', { n: p.widgets.length })}</span>
          </button>
        </li>
      {/each}
    </ul>

    {#if current}
      <div class="edit">
        <div class="field">
          <label for="page-name">{t('pages.name')}</label>
          <input id="page-name" type="text" value={current.title} oninput={(e) => ed.rename(current.id, e.currentTarget.value)} />
        </div>
        <div class="actions">
          <button type="button" class="btn small" disabled={index <= 0} onclick={() => ed.moveTo(current.id, index - 1)}>{t('pages.moveUp')}</button>
          <button type="button" class="btn small" disabled={index >= last} onclick={() => ed.moveTo(current.id, index + 1)}>{t('pages.moveDown')}</button>
          <button type="button" class="btn small" onclick={() => ed.setHidden(current.id, !current.hidden)}>{current.hidden ? t('pages.show') : t('pages.hide')}</button>
          <button type="button" class="btn small danger" onclick={() => ed.removePage(current.id)}>{t('pages.delete')}</button>
        </div>
        {#if current.hidden}<p class="muted">{t('pages.hiddenHelp')}</p>{/if}
      </div>
    {/if}
  {/if}

  <div class="add">
    <button type="button" class="btn" aria-expanded={adding} aria-controls="page-templates" onclick={() => (adding = !adding)}>{t('pages.add')}</button>
    {#if adding}
      <ul id="page-templates" class="templates" aria-label={t('pages.templates')}>
        {#each allTemplates as tpl (tpl.id)}
          <li>
            <button type="button" class="tpl" onclick={() => add(tpl.id, t(tpl.title))}>
              <span class="title">{t(tpl.name)}</span>
              <span class="count">{t(tpl.description)}</span>
            </button>
          </li>
        {/each}
      </ul>
    {/if}
  </div>
</section>

<style>
  .pages {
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
  .list,
  .templates {
    display: grid;
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .list {
    border-top: var(--line-soft);
  }
  .page,
  .tpl {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: var(--space-1) var(--space-3);
    width: 100%;
    min-height: 44px;
    padding: var(--space-2) var(--space-3);
    font: inherit;
    color: var(--text);
    text-align: start;
    background: transparent;
    border: 0;
    border-bottom: var(--line-soft);
    border-radius: 0;
  }
  .tpl {
    display: grid;
    gap: 0;
  }
  .page:hover,
  .tpl:hover {
    background: var(--surface-raised);
  }
  .page:active,
  .tpl:active {
    background: var(--border);
  }
  /* The current page gets a 3 px accent bar and a heavier weight, so it is not color alone. */
  .page[aria-current='page'] {
    font-weight: 600;
    background: var(--surface);
    box-shadow: inset 3px 0 0 var(--accent);
  }
  .title {
    font-weight: inherit;
  }
  .count,
  .tag {
    color: var(--text-muted);
    font-size: 0.8125rem;
    font-weight: 400;
  }
  .tag {
    padding: 0 var(--space-2);
    border: var(--line-soft);
  }
  .edit {
    display: grid;
    gap: var(--space-3);
  }
  .field {
    display: grid;
    gap: var(--space-2);
  }
  label {
    font-size: 0.8125rem;
    font-weight: 500;
  }
  input {
    width: 100%;
    min-height: 44px;
    padding: 0 var(--space-4);
    font: inherit;
    color: var(--text);
    background: var(--surface);
    border: var(--line);
    border-radius: 0;
  }
  input:focus-visible {
    border-color: var(--accent);
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }
  .btn.small {
    padding: 0 var(--space-3);
  }
  .danger {
    color: var(--crit);
    border-color: var(--crit);
  }
  .muted {
    color: var(--text-muted);
    font-size: 0.8125rem;
  }
  .add {
    display: grid;
    gap: var(--space-2);
  }
</style>

