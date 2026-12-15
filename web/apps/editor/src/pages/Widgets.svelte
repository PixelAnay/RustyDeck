<script lang="ts">
  import { tick } from 'svelte';
  import { agent } from '../lib/agent.svelte';
  import { CATEGORY_KEY, categories, filterCatalog, manifestOf, manifests, type Category } from '../lib/catalog';
  import { EditorState } from '../lib/editor.svelte';
  import { t } from '../lib/i18n';
  import AddToPage from '../lib/widgets/AddToPage.svelte';
  import WidgetPreview from '../lib/widgets/WidgetPreview.svelte';
  import { MARK_KEY, groupByCategory, hashFor, optionRows, previewLayoutFor, selectedFromHash, sizeText, stepIndex } from '../lib/widgets/model';

  let query = $state('');
  let category = $state<Category | 'all'>('all');
  let selected = $state<string | null>(selectedFromHash(window.location.hash));
  let detail: HTMLElement | undefined = $state();
  let listEl: HTMLElement | undefined = $state();

  const results = $derived(filterCatalog(manifests, { query, category }));
  const groups = $derived(groupByCategory(results));
  const m = $derived(selected !== null ? manifestOf(selected) : undefined);
  const rows = $derived(m ? optionRows(m) : []);
  const layout = $derived(m ? previewLayoutFor(m) : null);

  // The editor state is the same class the Layout screen uses, so adding a widget here goes through the same
  // add function, undo history and debounced save with revision checks. It is created per data source.
  let ed = $state.raw<EditorState | null>(null);
  let attempt = $state(0);

  function storage(): Storage | null {
    try {
      return window.localStorage;
    } catch {
      return null;
    }
  }

  $effect(() => {
    void attempt;
    const next = new EditorState(agent.api, storage(), 300, agent.demo ? 'demo' : 'live');
    ed = next;
    void next.init();
    return () => {
      void next.flush();
      next.dispose();
    };
  });

  function pick(type: string): void {
    selected = type;
    // replaceState does not fire hashchange, so the page heading keeps focus handling to the router.
    window.history.replaceState(null, '', hashFor(type));
    if (window.matchMedia('(max-width: 52rem)').matches) {
      void tick().then(() => {
        detail?.scrollIntoView({ block: 'start' });
        detail?.focus({ preventScroll: true });
      });
    }
  }

  function onHash(): void {
    selected = selectedFromHash(window.location.hash);
  }

  function onListKey(e: KeyboardEvent): void {
    const btns = [...(listEl?.querySelectorAll<HTMLButtonElement>('button.item') ?? [])];
    const at = btns.indexOf(document.activeElement as HTMLButtonElement);
    if (at < 0) return;
    const next = stepIndex(e.key, at, btns.length);
    if (next === null) return;
    e.preventDefault();
    btns[next]?.focus();
  }

  function clear(): void {
    query = '';
    category = 'all';
  }

  function onSearchKey(e: KeyboardEvent): void {
    if (e.key === 'Escape' && query !== '') {
      e.preventDefault();
      query = '';
    }
  }
</script>

<svelte:window onhashchange={onHash} />

<section class="screen">
  <header>
    <h1 id="page-title" tabindex="-1">{t('widgets.title')}</h1>
    <p class="hint">{t('widgets.lead')}</p>
  </header>

  <div class="panes">
    <div class="left">
      <div class="field">
        <label for="wd-search">{t('widgets.search')}</label>
        <input
          id="wd-search"
          class="input"
          type="search"
          autocomplete="off"
          placeholder={t('widgets.search.placeholder')}
          bind:value={query}
          onkeydown={onSearchKey}
        />
      </div>
      <div class="cats" role="group" aria-label={t('catalog.categories')}>
        <button type="button" class="cat" aria-pressed={category === 'all'} onclick={() => (category = 'all')}>{t('cat.all')}</button>
        {#each categories as c (c)}
          <button type="button" class="cat" aria-pressed={category === c} onclick={() => (category = c)}>{t(CATEGORY_KEY[c])}</button>
        {/each}
      </div>
      <p class="hint" aria-live="polite">{t('widgets.count', { n: results.length })}</p>

      {#if results.length === 0}
        <div class="none" role="status">
          <p>{t('widgets.none', { query })}</p>
          <button type="button" class="btn" onclick={clear}>{t('wd.clear')}</button>
        </div>
      {:else}
        <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
        <div class="list" role="group" aria-label={t('wd.list')} bind:this={listEl} onkeydown={onListKey}>
          {#each groups as g (g.category)}
            <h2 class="group">{t(g.label)}</h2>
            <ul>
              {#each g.items as item (item.type)}
                <li>
                  <button type="button" class="item" data-type={item.type} aria-current={selected === item.type ? 'true' : undefined} onclick={() => pick(item.type)}>
                    <span class="name">{t(item.name)}</span>
                    {#if item.needs.length > 0}
                      <span class="marks">
                        {#each item.needs as n, i (n.kind + i)}
                          <span class="mark" title={t(n.text)}>{t(MARK_KEY[n.kind])}<span class="visually-hidden">: {t(n.text)}</span></span>
                        {/each}
                      </span>
                    {/if}
                  </button>
                </li>
              {/each}
            </ul>
          {/each}
        </div>
      {/if}
    </div>

    <div class="right" bind:this={detail} tabindex="-1" aria-label={t('wd.detail')}>
      {#if m && layout}
        <div class="head">
          <h2 class="title">{t(m.name)}</h2>
          <p class="cat-name">{t(CATEGORY_KEY[m.category])}</p>
          <p>{t(m.description)}</p>
        </div>

        <section class="block" aria-labelledby="wd-preview-title">
          <h3 id="wd-preview-title">{t('wd.preview.title')}</h3>
          <WidgetPreview {layout} ratio={m.size.default[0] / m.size.default[1]} size={m.size.default} demo={agent.demo} />
        </section>

        <section class="block" aria-labelledby="wd-size-title">
          <h3 id="wd-size-title">{t('wd.size.title')}</h3>
          <dl>
            <dt>{t('wd.size.default')}</dt>
            <dd>{sizeText(m.size.default)}</dd>
            <dt>{t('wd.size.min')}</dt>
            <dd>{sizeText(m.size.min)}</dd>
            <dt>{t('wd.size.max')}</dt>
            <dd>{sizeText(m.size.max)}</dd>
          </dl>
        </section>

        <section class="block" aria-labelledby="wd-needs-title">
          <h3 id="wd-needs-title">{t('wd.needs.title')}</h3>
          {#if m.needs.length === 0}
            <p class="hint">{t('wd.needs.none')}</p>
          {:else}
            <ul class="plain">
              {#each m.needs as n, i (n.kind + i)}
                <li><span class="mark">{t(MARK_KEY[n.kind])}</span> {t(n.text)}</li>
              {/each}
            </ul>
          {/if}
        </section>

        <section class="block" aria-labelledby="wd-opts-title">
          <h3 id="wd-opts-title">{t('wd.options.title')}</h3>
          {#if rows.length === 0}
            <p class="hint">{t('wd.options.none')}</p>
          {:else}
            <ul class="plain opts">
              {#each rows as r (r.key)}
                <li>
                  <p class="opt-name">{r.label}{#if r.advanced}<span class="mark">{t('wd.options.advanced')}</span>{/if}</p>
                  <p class="hint">{r.value === null ? t('wd.options.empty') : t('wd.options.default', { value: r.value })}</p>
                  {#if r.choices.length > 0}<p class="hint">{t('wd.options.choices', { list: r.choices.join(', ') })}</p>{/if}
                  {#if r.help}<p class="hint">{r.help}</p>{/if}
                </li>
              {/each}
            </ul>
            <p class="hint">{t('wd.options.note')}</p>
          {/if}
        </section>

        {#if ed}
          <AddToPage {ed} {m} onretry={() => (attempt += 1)} />
        {/if}
      {:else}
        <p class="hint pick">{t('wd.none.pick')}</p>
      {/if}
    </div>
  </div>
</section>

<style>
  .screen {
    display: grid;
    gap: var(--space-6);
  }
  header {
    display: grid;
    gap: var(--space-2);
  }
  h1:focus {
    outline: none;
  }
  .hint {
    color: var(--text-muted);
  }
  .panes {
    display: grid;
    grid-template-columns: minmax(15rem, 20rem) minmax(0, 1fr);
    gap: var(--space-7);
    align-items: start;
  }
  .left {
    display: grid;
    gap: var(--space-4);
    padding-right: var(--space-6);
    border-right: var(--line-soft);
  }
  .field {
    display: grid;
    gap: var(--space-2);
  }
  .field label {
    font-size: 0.8125rem;
    font-weight: 500;
  }
  .cats {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }
  .cat {
    min-height: 32px;
    padding: 0 var(--space-4);
    font: inherit;
    font-size: 0.8125rem;
    color: var(--text);
    background: transparent;
    border: var(--line-soft);
    border-radius: 0;
  }
  .cat:hover {
    border: var(--line);
  }
  .cat[aria-pressed='true'] {
    border: 1px solid var(--accent);
    font-weight: 600;
  }
  .none {
    display: grid;
    gap: var(--space-3);
    justify-items: start;
    padding: var(--space-4) 0;
    border-top: var(--line-soft);
  }
  .none p {
    color: var(--text-muted);
  }
  .list ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .group {
    margin-top: var(--space-5);
    padding-bottom: var(--space-2);
    border-bottom: var(--line-soft);
    font-size: 0.75rem;
    font-weight: 600;
    letter-spacing: 0.04em;
    text-transform: uppercase;
    color: var(--text-muted);
  }
  .group:first-child {
    margin-top: 0;
  }
  .item {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    width: 100%;
    min-height: 40px;
    padding: 0 var(--space-3);
    font: inherit;
    text-align: left;
    color: var(--text);
    background: transparent;
    border: 0;
    border-left: 2px solid transparent;
    border-radius: 0;
  }
  .item:hover {
    background: var(--surface);
  }
  .item[aria-current='true'] {
    border-left-color: var(--accent);
    font-weight: 600;
    background: var(--surface);
  }
  .marks {
    display: inline-flex;
    gap: var(--space-2);
  }
  .mark {
    font-size: 0.6875rem;
    line-height: 1;
    padding: 2px var(--space-2);
    color: var(--text-muted);
    border: var(--line-soft);
    white-space: nowrap;
  }
  .right {
    display: grid;
    gap: var(--space-6);
    min-width: 0;
  }
  .right:focus {
    outline: none;
  }
  .head {
    display: grid;
    gap: var(--space-2);
  }
  .title {
    font-size: 1.25rem;
  }
  .cat-name {
    color: var(--text-muted);
    font-size: 0.8125rem;
  }
  .head p:last-child {
    max-width: 60ch;
  }
  .block {
    display: grid;
    gap: var(--space-3);
    padding-top: var(--space-5);
    border-top: var(--line-soft);
  }
  h3 {
    font-size: 0.8125rem;
    font-weight: 600;
    color: var(--text-muted);
  }
  dl {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: var(--space-2) var(--space-5);
    margin: 0;
  }
  dt {
    color: var(--text-muted);
  }
  dd {
    margin: 0;
  }
  .plain {
    display: grid;
    gap: var(--space-3);
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .opts li {
    display: grid;
    gap: var(--space-1);
  }
  .opt-name {
    display: flex;
    gap: var(--space-3);
    align-items: center;
    font-weight: 500;
  }
  .pick {
    padding-top: var(--space-5);
  }
  :global(.right > section.add) {
    padding-top: var(--space-5);
    border-top: var(--line-soft);
  }

  @media (max-width: 52rem) {
    .panes {
      grid-template-columns: minmax(0, 1fr);
      gap: var(--space-6);
    }
    .left {
      padding-right: 0;
      border-right: 0;
      padding-bottom: var(--space-6);
      border-bottom: var(--line-soft);
    }
  }
</style>
