<script lang="ts">
  import Page from '../lib/Page.svelte';
  import { t } from '../lib/i18n';
  import { CATEGORY_KEY, categories, filterCatalog, manifests, type Category } from '../lib/catalog';

  let query = $state('');
  let category = $state<Category | 'all'>('all');
  const results = $derived(filterCatalog(manifests, { query, category }));
</script>

<Page title={t('widgets.title')} lead={t('widgets.lead')}>
  <div class="tools">
    <input
      type="search"
      aria-label={t('widgets.search')}
      placeholder={t('widgets.search.placeholder')}
      bind:value={query}
    />
    <div class="chips" role="group" aria-label={t('catalog.categories')}>
      <button type="button" aria-pressed={category === 'all'} onclick={() => (category = 'all')}>{t('cat.all')}</button>
      {#each categories as c (c)}
        <button type="button" aria-pressed={category === c} onclick={() => (category = c)}>{t(CATEGORY_KEY[c])}</button>
      {/each}
    </div>
    <p class="count" aria-live="polite">{t('widgets.count', { n: results.length })}</p>
  </div>

  {#if results.length === 0}
    <p class="none">{t('widgets.none', { query })}</p>
  {:else}
    <ul class="list">
      {#each results as m (m.type)}
        <li>
          <h2>{t(m.name)}</h2>
          <p>{t(m.description)}</p>
          <p class="meta">
            {t(CATEGORY_KEY[m.category])}. {t('widgets.size', { w: m.size.default[0], h: m.size.default[1] })}
          </p>
          <p class="meta">
            {#if m.needs.length === 0}
              {t('widgets.noneNeeded')}
            {:else}
              {t('widgets.needs')}: {m.needs.map((n) => t(n.text)).join(' ')}
            {/if}
          </p>
        </li>
      {/each}
    </ul>
  {/if}
</Page>

<style>
  .tools {
    display: grid;
    gap: var(--space-3);
  }
  input[type='search'] {
    padding: var(--space-2) var(--space-3);
    border: 1px solid var(--border-strong);
    border-radius: 6px;
    background: var(--surface);
    color: var(--text);
    font: inherit;
    max-width: 24rem;
  }
  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }
  .chips button {
    padding: var(--space-1) var(--space-3);
    border: 1px solid var(--border-strong);
    border-radius: 999px;
    background: var(--surface);
    color: var(--text);
    font: inherit;
    cursor: pointer;
  }
  .chips button[aria-pressed='true'] {
    background: var(--accent);
    border-color: var(--accent);
    color: var(--accent-contrast);
  }
  .count,
  .meta,
  .none {
    margin: 0;
    color: var(--text-muted);
  }
  .list {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(16rem, 1fr));
    gap: var(--space-3);
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .list li {
    display: grid;
    gap: var(--space-1);
    padding: var(--space-3);
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--surface-raised);
  }
  h2 {
    margin: 0;
    font-size: 1rem;
  }
  p {
    margin: 0;
  }
</style>
