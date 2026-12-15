<script lang="ts">
  import { agent } from './agent.svelte';
  import { t } from './i18n';
  import { PANEL_LANGUAGES, PanelSettings, themeChoices, type PanelBuiltinTheme } from './panel-settings.svelte';

  const model = new PanelSettings(agent.api);
  void model.load();

  const values = $derived(model.values);
  const choices = $derived(values ? themeChoices(model.userThemes, values.theme) : []);
  const builtin = $derived(choices.filter((c) => !c.user));
  const own = $derived(choices.filter((c) => c.user));
  const languages = $derived(
    values && !PANEL_LANGUAGES.some((l) => l.tag === values.language) ? [...PANEL_LANGUAGES, { tag: values.language, label: values.language }] : PANEL_LANGUAGES
  );

  const clocks = [
    { value: true, label: 'ps.clock.24' },
    { value: false, label: 'ps.clock.12' }
  ] as const;
  const units = [
    { value: 'metric', label: 'ps.units.metric' },
    { value: 'imperial', label: 'ps.units.imperial' }
  ] as const;
</script>

<section class="stack" aria-labelledby="ps-title">
  <h2 id="ps-title">{t('ps.title')}</h2>
  <p class="hint">{t('ps.lead')}</p>

  {#if model.loadError}
    <p class="msg-err" role="alert">
      {t('auto.err.load', { reason: model.loadError })}
      <button type="button" class="btn" onclick={() => model.load()}>{t('save.retry')}</button>
    </p>
  {:else if !values}
    <p class="hint" role="status">{t('auto.loading')}</p>
  {:else}
    <label class="field">
      <span>{t('ps.theme')}</span>
      <select class="input" value={values.theme} onchange={(e) => model.set({ theme: e.currentTarget.value })}>
        <optgroup label={t('ps.theme.builtin')}>
          {#each builtin as c (c.value)}
            <option value={c.value}>{t(`theme.${c.value as PanelBuiltinTheme}`)}</option>
          {/each}
        </optgroup>
        {#if own.length > 0}
          <optgroup label={t('ps.theme.user')}>
            {#each own as c (c.value)}
              <option value={c.value}>{c.missing ? t('ps.theme.missing', { name: c.value }) : c.value}</option>
            {/each}
          </optgroup>
        {/if}
      </select>
      <span class="hint">{t('ps.theme.help')}</span>
    </label>

    <fieldset>
      <legend>{t('ps.clock')}</legend>
      <div class="row">
        {#each clocks as c (c.label)}
          <label class="pick" class:selected={values.clock24h === c.value}>
            <input type="radio" name="ps-clock" checked={values.clock24h === c.value} onchange={() => model.set({ clock24h: c.value })} />
            <span>{t(c.label)}</span>
          </label>
        {/each}
      </div>
    </fieldset>

    <fieldset>
      <legend>{t('ps.units')}</legend>
      <div class="row">
        {#each units as u (u.value)}
          <label class="pick" class:selected={values.units === u.value}>
            <input type="radio" name="ps-units" checked={values.units === u.value} onchange={() => model.set({ units: u.value })} />
            <span>{t(u.label)}</span>
          </label>
        {/each}
      </div>
      <p class="hint">{t('ps.units.help')}</p>
    </fieldset>

    <label class="field">
      <span>{t('ps.language')}</span>
      <select class="input" value={values.language} onchange={(e) => model.set({ language: e.currentTarget.value })}>
        {#each languages as l (l.tag)}<option value={l.tag}>{l.label}</option>{/each}
      </select>
      <span class="hint">{t('ps.language.help')}</span>
    </label>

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
  .pick {
    position: relative;
    display: inline-flex;
    align-items: center;
    min-height: 44px;
    padding: 0 var(--space-5);
    border: var(--line);
    background: var(--surface);
  }
  .pick:hover {
    background: var(--surface-raised);
  }
  .pick.selected {
    border-color: var(--accent);
    font-weight: 600;
    box-shadow: inset 0 -2px 0 var(--accent);
  }
  .pick input {
    position: absolute;
    inset: 0;
    margin: 0;
    opacity: 0;
    cursor: pointer;
  }
  .pick:has(input:focus-visible) {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
</style>
