<script lang="ts">
  import Page from '../lib/Page.svelte';
  import { THEME_PREFS } from '../lib/theme';
  import { theme } from '../lib/theme.svelte';
  import { t, type MessageKey } from '../lib/i18n';

  const labels: Record<(typeof THEME_PREFS)[number], MessageKey> = {
    system: 'theme.system',
    paper: 'theme.paper',
    graphite: 'theme.graphite',
    black: 'theme.black'
  };
</script>

<Page title={t('settings.title')} lead={t('settings.lead')}>
  <fieldset>
    <legend>{t('settings.theme')}</legend>
    <div class="options">
      {#each THEME_PREFS as pref (pref)}
        <label class:selected={theme.pref === pref}>
          <input
            type="radio"
            name="theme"
            value={pref}
            checked={theme.pref === pref}
            onchange={() => theme.set(pref)}
          />
          <span>{t(labels[pref])}</span>
        </label>
      {/each}
    </div>
    <p class="help">{t('settings.theme.help')}</p>
  </fieldset>
  <p class="help">{t('settings.planned')}</p>
</Page>

<style>
  fieldset {
    margin: 0;
    padding: 0;
    border: 0;
    display: grid;
    gap: var(--space-3);
  }
  legend {
    padding: 0;
    margin-bottom: var(--space-3);
    font-weight: 600;
  }
  .options {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-3);
  }
  label {
    position: relative;
    display: inline-flex;
    align-items: center;
    min-height: 44px;
    padding: 0 var(--space-5);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-control);
    background: var(--surface);
  }
  label:hover {
    background: var(--surface-raised);
  }
  label.selected {
    border-color: var(--text);
    font-weight: 600;
    box-shadow: inset 0 -2px 0 var(--text);
  }
  /* The radio is the control; it stays focusable and the label draws the focus ring. */
  input {
    position: absolute;
    inset: 0;
    margin: 0;
    opacity: 0;
    cursor: pointer;
  }
  label:has(input:focus-visible) {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  .help {
    color: var(--text-muted);
  }
</style>
