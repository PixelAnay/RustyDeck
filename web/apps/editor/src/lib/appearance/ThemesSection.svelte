<script lang="ts">
  import { agent } from '../agent.svelte';
  import { RevisionConflictError, type Versioned } from '../api';
  import { loadThemes, saveThemes } from '../automation-api';
  import { reasonOf } from '../devices/errors';
  import { t } from '../i18n';
  import {
    BUILTIN_TOKENS,
    MAX_CSS_BYTES,
    TOKEN_LABEL,
    TOKEN_NAMES,
    checkContrast,
    isHex,
    lintCss,
    themeProblems,
    type ThemesFile,
    type UserTheme
  } from '../appearance';

  let file = $state<Versioned<ThemesFile> | null>(null);
  let loadError = $state('');
  let draft = $state<UserTheme | null>(null);
  let editing = $state<string | null>(null);
  let base = $state<'paper' | 'graphite' | 'black'>('graphite');
  let saving = $state(false);
  let saveError = $state('');
  let showProblems = $state(false);

  const themes = $derived(file?.data.themes ?? []);
  const others = $derived(themes.filter((x) => x.name !== editing));
  const problems = $derived(draft ? themeProblems(draft, others) : []);
  const cssProblems = $derived(draft ? lintCss(draft.css) : []);
  const contrast = $derived(draft ? checkContrast(draft.tokens) : []);
  const style = $derived(
    draft ? TOKEN_NAMES.filter((n) => isHex(draft!.tokens[n])).map((n) => `--${n}:${draft!.tokens[n]}`).join(';') : ''
  );

  async function load(): Promise<void> {
    loadError = '';
    try {
      file = await loadThemes(agent.api);
    } catch (error) {
      loadError = reasonOf(error);
    }
  }
  void load();

  function begin(): void {
    draft = { name: '', tokens: { ...BUILTIN_TOKENS[base] }, css: '' };
    editing = null;
    showProblems = false;
    saveError = '';
  }
  function edit(theme: UserTheme): void {
    draft = structuredClone($state.snapshot(theme));
    editing = theme.name;
    showProblems = false;
    saveError = '';
  }

  async function write(next: UserTheme[]): Promise<boolean> {
    if (!file) return false;
    saving = true;
    saveError = '';
    try {
      file = await saveThemes(agent.api, { ...file.data, themes: next }, file.revision);
      return true;
    } catch (error) {
      saveError = error instanceof RevisionConflictError ? t('api.conflict') : t('auto.err.save', { reason: reasonOf(error) });
      if (error instanceof RevisionConflictError) void load();
      return false;
    } finally {
      saving = false;
    }
  }

  async function save(): Promise<void> {
    if (!draft) return;
    showProblems = true;
    if (problems.length > 0 || cssProblems.length > 0) return;
    const clean = $state.snapshot(draft);
    const next = editing === null ? [...themes, clean] : themes.map((x) => (x.name === editing ? clean : x));
    if (await write(next)) draft = null;
  }

  async function remove(name: string): Promise<void> {
    await write(themes.filter((x) => x.name !== name));
  }

  function setToken(name: (typeof TOKEN_NAMES)[number], value: string): void {
    if (draft) draft.tokens[name] = value.trim();
  }
</script>

<section class="stack" aria-labelledby="th-title">
  <h2 id="th-title">{t('th.title')}</h2>
  <p class="hint">{t('th.lead')}</p>

  {#if loadError}
    <p class="msg-err" role="alert">{t('auto.err.load', { reason: loadError })} <button type="button" class="btn" onclick={load}>{t('save.retry')}</button></p>
  {:else if !file}
    <p class="hint" role="status">{t('auto.loading')}</p>
  {:else}
    {#if themes.length === 0 && !draft}
      <p class="hint">{t('th.none')}</p>
    {:else if themes.length > 0}
      <ul class="items">
        {#each themes as theme (theme.name)}
          <li>
            <div class="main">
              <strong class="mono">{theme.name}</strong>
              <span class="hint">{theme.css.trim() ? t('th.withCss') : t('th.noCss')}</span>
            </div>
            <div class="row">
              <button type="button" class="btn" onclick={() => edit(theme)}>{t('auto.edit')}</button>
              <button type="button" class="btn btn-danger" disabled={saving} onclick={() => remove(theme.name)}>{t('auto.delete')}</button>
            </div>
          </li>
        {/each}
      </ul>
    {/if}

    {#if !draft}
      <div class="row">
        <label class="field inline">
          <span>{t('th.startFrom')}</span>
          <select class="input" bind:value={base}>
            <option value="paper">{t('theme.paper')}</option>
            <option value="graphite">{t('theme.graphite')}</option>
            <option value="black">{t('theme.black')}</option>
          </select>
        </label>
        <button type="button" class="btn btn-primary" onclick={begin}>{t('th.new')}</button>
      </div>
      {#if saveError}<p class="msg-err" role="alert">{saveError}</p>{/if}
    {:else}
      <form class="formbox" onsubmit={(e) => { e.preventDefault(); void save(); }} aria-label={t('th.form')}>
        <label class="field">
          <span>{t('th.name')}</span>
          <input class="input mono" type="text" bind:value={draft.name} maxlength="32" aria-invalid={showProblems && problems.some((p) => p === 'th.err.name' || p === 'th.err.exists')} />
          <span class="hint">{t('th.name.help')}</span>
        </label>

        <fieldset>
          <legend>{t('th.colors')}</legend>
          <div class="colors">
            {#each TOKEN_NAMES as name (name)}
              <div class="color">
                <label for={`tk-${name}`}>{t(TOKEN_LABEL[name])}</label>
                <div class="row tight">
                  <input class="swatch" type="color" aria-label={t(TOKEN_LABEL[name])} value={isHex(draft.tokens[name]) ? draft.tokens[name] : '#000000'} oninput={(e) => setToken(name, e.currentTarget.value)} />
                  <input id={`tk-${name}`} class="input mono hex" type="text" maxlength="7" value={draft.tokens[name]} oninput={(e) => setToken(name, e.currentTarget.value)} aria-invalid={!isHex(draft.tokens[name])} />
                </div>
              </div>
            {/each}
          </div>
        </fieldset>

        <div class="sample" {style} role="img" aria-label={t('th.preview')}>
          <strong>{t('ap.preview.title')}</strong>
          <span class="muted">{t('ap.preview.body')}</span>
          <span class="row tight"><span class="pill ok">{t('th.preview.ok')}</span><span class="pill warn">{t('th.preview.warn')}</span><span class="pill crit">{t('th.preview.crit')}</span></span>
          <span class="accent">{t('th.preview.accent')}</span>
        </div>

        <div class="stack tight" aria-live="polite">
          <strong>{t('th.contrast')}</strong>
          <ul class="contrast">
            {#each contrast as c (c.fg + c.bg)}
              <li class={c.pass ? 'msg-ok' : 'msg-err'}>
                {t(c.pass ? 'th.contrast.pass' : 'th.contrast.fail', { fg: t(TOKEN_LABEL[c.fg]), bg: t(TOKEN_LABEL[c.bg]), ratio: c.ratio, min: c.min })}
              </li>
            {/each}
          </ul>
          <p class="hint">{t('th.contrast.help')}</p>
        </div>

        <label class="field">
          <span>{t('css.title')}</span>
          <textarea class="input css" bind:value={draft.css} spellcheck="false" aria-invalid={cssProblems.length > 0} aria-describedby="css-help"></textarea>
          <span class="hint" id="css-help">{t('css.help', { max: Math.round(MAX_CSS_BYTES / 1024) })}</span>
        </label>
        {#if cssProblems.length > 0}
          <ul class="problems msg-err" role="alert">
            {#each cssProblems as p, i (i)}<li>{t(p.message)}{p.detail ? `: ${p.detail}` : ''}</li>{/each}
          </ul>
        {/if}

        {#if showProblems && problems.length > 0}
          <ul class="problems msg-err" role="alert">
            {#each problems as p, i (i)}<li>{t(p)}</li>{/each}
          </ul>
        {/if}
        {#if saveError}<p class="msg-err" role="alert">{saveError}</p>{/if}
        <div class="row">
          <button type="submit" class="btn btn-primary" disabled={saving}>{saving ? t('save.saving') : t('auto.save')}</button>
          <button type="button" class="btn" onclick={() => (draft = null)}>{t('auto.cancel')}</button>
        </div>
      </form>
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
  fieldset {
    margin: 0;
    padding: 0;
    border: 0;
  }
  legend {
    padding: 0;
    margin-bottom: var(--space-3);
    font-weight: 500;
  }
  .formbox {
    display: grid;
    gap: var(--space-5);
    padding-top: var(--space-5);
    border-top: var(--line-soft);
  }
  .inline {
    grid-auto-flow: column;
    align-items: center;
    gap: var(--space-3);
  }
  .colors {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(13rem, 1fr));
    gap: var(--space-4);
  }
  .color {
    display: grid;
    gap: var(--space-2);
  }
  .tight {
    gap: var(--space-2);
  }
  .swatch {
    width: 44px;
    height: 44px;
    padding: 2px;
    background: transparent;
    border: var(--line);
  }
  .hex {
    width: 8rem;
  }
  .sample {
    display: grid;
    gap: var(--space-2);
    padding: var(--space-5);
    background: var(--bg, #000);
    color: var(--text, #fff);
    border: 1px dotted var(--border-strong, #888);
  }
  .sample .muted {
    color: var(--text-muted, #aaa);
  }
  .sample .accent {
    justify-self: start;
    padding: var(--space-2) var(--space-4);
    background: var(--accent, #e0763a);
    color: var(--accent-contrast, #000);
  }
  .pill {
    padding: 0 var(--space-3);
    background: var(--surface, #222);
    border: 1px dotted currentColor;
  }
  .pill.ok {
    color: var(--ok, #5baf7a);
  }
  .pill.warn {
    color: var(--warn, #d8b24a);
  }
  .pill.crit {
    color: var(--crit, #e05a4f);
  }
  .contrast {
    margin: 0;
    padding: 0;
    list-style: none;
    display: grid;
    gap: var(--space-1);
  }
  .css {
    min-height: 10rem;
  }
  .problems {
    margin: 0;
    padding-inline-start: var(--space-5);
  }
</style>
