<script lang="ts">
  import { tick } from 'svelte';
  import { agent } from './agent.svelte';
  import Toggle from './devices/Toggle.svelte';
  import { t } from './i18n';
  import { coordsText, MAX_QUERY, placeWhere, WeatherSettings, type PlaceHit } from './weather-settings.svelte';

  const model = new WeatherSettings(agent.api);
  void model.load();

  const values = $derived(model.values);
  const searching = $derived(model.choosing || (values !== null && values.place === null));

  let input: HTMLInputElement | undefined = $state();
  let changeButton: HTMLButtonElement | undefined = $state();

  async function change(): Promise<void> {
    model.openSearch();
    await tick();
    input?.focus();
  }

  async function pick(hit: PlaceHit): Promise<void> {
    await model.choose(hit);
    await tick();
    changeButton?.focus();
  }

  async function cancel(): Promise<void> {
    model.closeSearch();
    await tick();
    changeButton?.focus();
  }

  function onKey(e: KeyboardEvent): void {
    if (e.key === 'Enter') {
      e.preventDefault();
      void model.search();
    } else if (e.key === 'Escape' && values?.place) {
      void cancel();
    }
  }

  const stateText = $derived.by(() => {
    switch (model.searchState) {
      case 'short':
        return t('wx.state.short');
      case 'waiting':
        return t('wx.state.waiting');
      case 'searching':
        return t('wx.state.searching');
      case 'done':
        return model.hits.length === 0
          ? t('wx.state.none', { query: model.query.trim() })
          : t('wx.state.found', { count: model.hits.length });
      default:
        return '';
    }
  });
</script>

<section class="stack" aria-labelledby="wx-title">
  <h2 id="wx-title">{t('wx.title')}</h2>
  <p class="hint">{t('wx.lead')}</p>

  {#if model.loadError}
    <p class="msg-err" role="alert">
      {t('auto.err.load', { reason: model.loadError })}
      <button type="button" class="btn" onclick={() => model.load()}>{t('save.retry')}</button>
    </p>
  {:else if !values}
    <p class="hint" role="status">{t('auto.loading')}</p>
  {:else}
    <div class="group">
      <Toggle label={t('wx.enable')} hint={t('wx.enable.help')} checked={values.enabled} onchange={(on) => model.setEnabled(on)} />
    </div>

    <div class="group" role="group" aria-labelledby="wx-place">
      <h3 id="wx-place">{t('wx.place')}</h3>

      {#if values.place && !model.choosing}
        <div class="current">
          <div class="main">
            <strong data-testid="wx-place-name">{values.place.name}</strong>
            <span class="hint">{t('wx.place.coords', { coords: coordsText(values.place) })}</span>
          </div>
          <div class="row">
            <button type="button" class="btn" bind:this={changeButton} onclick={change}>{t('wx.change')}</button>
            <button type="button" class="btn" onclick={() => model.clearPlace()}>{t('wx.clear')}</button>
          </div>
        </div>
      {:else}
        {#if !values.place}
          <p class={values.enabled ? 'msg-warn' : 'hint'}>{values.enabled ? t('wx.needsPlace') : t('wx.place.none')}</p>
        {/if}
        <div class="search">
          <label class="field" for="wx-q">
            <span>{t('wx.search')}</span>
          </label>
          <div class="row">
            <input
              id="wx-q"
              class="input q"
              type="search"
              autocomplete="off"
              spellcheck="false"
              maxlength={MAX_QUERY}
              value={model.query}
              aria-describedby="wx-q-help wx-q-state"
              oninput={(e) => model.typed(e.currentTarget.value)}
              onkeydown={onKey}
              bind:this={input}
            />
            {#if values.place}
              <button type="button" class="btn" onclick={cancel}>{t('wx.cancel')}</button>
            {/if}
          </div>
          <p class="hint" id="wx-q-help">{t('wx.search.help')}</p>
          <p class="hint" id="wx-q-state" role="status">{stateText}</p>

          {#if model.searchState === 'error'}
            <p class="msg-err" role="alert">
              {model.searchError}
              <button type="button" class="btn" onclick={() => model.search()}>{t('wx.retrySearch')}</button>
            </p>
          {/if}

          {#if model.searchState === 'done' && model.hits.length > 0}
            <ul class="items hits" aria-label={t('wx.results')}>
              {#each model.hits as hit (`${hit.name}|${hit.lat}|${hit.lon}`)}
                <li>
                  <button type="button" class="hit" onclick={() => pick(hit)}>
                    <span class="name">{hit.name}</span>
                    {#if placeWhere(hit)}<span class="where">{placeWhere(hit)}</span>{/if}
                  </button>
                </li>
              {/each}
            </ul>
          {/if}
        </div>
      {/if}
    </div>

    {#if model.status === 'error'}
      <p class="msg-err" role="alert">
        {model.errorText}
        <button type="button" class="btn" onclick={() => model.retry()}>{t('save.retry')}</button>
      </p>
    {:else}
      <p class="hint" role="status">
        {model.status === 'saved' ? t('save.saved') : model.status === 'pending' ? t('save.pending') : t('save.saving')}
      </p>
    {/if}
  {/if}
</section>

<style>
  section {
    padding-top: var(--space-6);
    border-top: var(--line);
  }
  h2 {
    margin: 0;
    font-size: 1rem;
  }
  h3 {
    margin: 0;
    font-size: 0.9375rem;
    font-weight: 600;
  }
  .group {
    display: grid;
    gap: var(--space-4);
    padding-top: var(--space-5);
    border-top: var(--line-soft);
    max-width: 40rem;
  }
  .group p {
    margin: 0;
  }
  .current {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-4);
  }
  .main {
    display: grid;
    gap: var(--space-1);
    min-width: 0;
  }
  .search {
    display: grid;
    gap: var(--space-3);
  }
  .q {
    flex: 1 1 14rem;
    min-width: 0;
  }
  .msg-warn {
    color: var(--text);
    border-inline-start: 2px solid var(--accent);
    padding-inline-start: var(--space-3);
  }
  .hits {
    max-width: 40rem;
  }
  .hits > li {
    padding: 0;
  }
  .hit {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: var(--space-2) var(--space-4);
    width: 100%;
    min-height: 44px;
    padding: var(--space-3) var(--space-3);
    border: 0;
    background: transparent;
    color: var(--text);
    font: inherit;
    text-align: start;
    cursor: pointer;
  }
  .hit:hover {
    background: var(--surface-raised);
  }
  .name {
    font-weight: 600;
  }
  .where {
    color: var(--text-muted);
  }
</style>
