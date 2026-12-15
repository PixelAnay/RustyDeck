<script lang="ts">
  import { CATEGORY_KEY, categories, filterCatalog, fold, manifests, type Category, type Manifest } from '../catalog';
  import type { EditorState } from '../editor.svelte';
  import { t } from '../i18n';

  let { ed }: { ed: EditorState } = $props();

  let query = $state('');
  let category = $state<Category | 'all'>('all');

  const results = $derived(filterCatalog(manifests, { query, category }));
  const pageHits = $derived.by(() => {
    const words = fold(query).split(/\s+/).filter(Boolean);
    if (words.length === 0) return [];
    return ed.doc.pages.filter((p) => words.every((w) => fold(p.title).includes(w)));
  });
  const noPage = $derived(ed.page === undefined);

  function badgeText(m: Manifest): string[] {
    return m.needs.map((n) => `${t(`badge.${n.kind}`)}: ${t(n.text)}`);
  }

  function add(m: Manifest): void {
    ed.addWidgetOfType(m.type);
  }

  function onSearchKey(e: KeyboardEvent): void {
    if (e.key === 'Escape' && query !== '') {
      e.preventDefault();
      query = '';
    }
  }
</script>

<section class="catalog" aria-labelledby="catalog-title">
  <h2 id="catalog-title">{t('catalog.title')}</h2>

  <div class="field">
    <label for="catalog-search">{t('catalog.search')}</label>
    <input
      id="catalog-search"
      type="search"
      autocomplete="off"
      placeholder={t('catalog.search.placeholder')}
      aria-keyshortcuts="/"
      bind:value={query}
      onkeydown={onSearchKey}
    />
  </div>

  <div class="cats" role="group" aria-label={t('catalog.categories')}>
    <button type="button" class="chipbtn" aria-pressed={category === 'all'} onclick={() => (category = 'all')}>{t('cat.all')}</button>
    {#each categories as c (c)}
      <button type="button" class="chipbtn" aria-pressed={category === c} onclick={() => (category = c)}>{t(CATEGORY_KEY[c])}</button>
    {/each}
  </div>

  {#if pageHits.length > 0}
    <h3>{t('catalog.pages')}</h3>
    <ul class="list">
      {#each pageHits as p (p.id)}
        <li class="row">
          <span class="grow">{p.title}</span>
          <button type="button" class="btn small" onclick={() => ed.selectPage(p.id)}>{t('catalog.goTo', { name: p.title })}</button>
        </li>
      {/each}
    </ul>
    <h3>{t('catalog.widgets')}</h3>
  {/if}

  {#if noPage}
    <p class="note" role="status">{t('catalog.noPage')}</p>
  {/if}

  {#if results.length === 0}
    <div class="none" role="status">
      <p>{t('catalog.none', { query })}</p>
      <button type="button" class="btn small" onclick={() => { query = ''; category = 'all'; }}>{t('catalog.clear')}</button>
    </div>
  {:else}
    <ul class="list" aria-label={t('catalog.widgets')}>
      {#each results as m (m.type)}
        <li class="item" data-type={m.type}>
          <div class="grow">
            <p class="name">{t(m.name)}</p>
            <p class="desc">{t(m.description)}</p>
            {#if m.needs.length > 0}
              <ul class="needs">
                {#each m.needs as n, i (n.kind + i)}
                  <li class="need" title={badgeText(m)[i]}>{t(`badge.${n.kind}`)}<span class="visually-hidden">: {t(n.text)}</span></li>
                {/each}
              </ul>
            {/if}
          </div>
          <button type="button" class="btn small" disabled={noPage} aria-label={t('catalog.add', { name: t(m.name) })} onclick={() => add(m)}>{t('catalog.addShort')}</button>
        </li>
      {/each}
    </ul>
  {/if}
</section>

<style>
  .catalog {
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
    font-size: 0.75rem;
    font-weight: 600;
    color: var(--text-muted);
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
  input::placeholder {
    color: var(--text-muted);
  }
  .cats {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }
  .chipbtn {
    min-height: 32px;
    padding: 0 var(--space-3);
    font: inherit;
    font-size: 0.8125rem;
    color: var(--text-muted);
    background: transparent;
    border: var(--line-soft);
    border-radius: 0;
  }
  .chipbtn:hover {
    color: var(--text);
    background: var(--surface-raised);
  }
  .chipbtn:active {
    background: var(--border);
  }
  .chipbtn[aria-pressed='true'] {
    font-weight: 600;
    color: var(--text);
    border: var(--line);
    background: var(--surface-raised);
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  .list {
    display: grid;
    margin: 0;
    padding: 0;
    list-style: none;
    border-top: var(--line-soft);
  }
  .item,
  .row {
    display: flex;
    gap: var(--space-3);
    align-items: center;
    padding: var(--space-2) 0;
    border-bottom: var(--line-soft);
  }
  .item {
    align-items: flex-start;
  }
  .grow {
    flex: 1;
    min-width: 0;
  }
  .name {
    font-weight: 600;
  }
  .desc {
    color: var(--text-muted);
    font-size: 0.8125rem;
  }
  .needs {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
    margin: var(--space-2) 0 0;
    padding: 0;
    list-style: none;
  }
  .need {
    padding: 0 var(--space-2);
    color: var(--text-muted);
    font-size: 0.75rem;
    border: var(--line-soft);
  }
  .note {
    color: var(--text-muted);
    font-size: 0.8125rem;
  }
  .none {
    display: grid;
    gap: var(--space-3);
    justify-items: start;
    padding: var(--space-4);
    border: var(--line);
    color: var(--text-muted);
  }
  .btn.small {
    min-height: 44px;
    padding: 0 var(--space-4);
  }
</style>

