<script lang="ts">
  import Page from '../lib/Page.svelte';
  import { THEME_PREFS } from '../lib/theme';
  import { theme } from '../lib/theme.svelte';
  import { t, type MessageKey } from '../lib/i18n';
  import { agent } from '../lib/agent.svelte';
  import { loadFonts } from '../lib/automation-api';
  import type { FontEntry } from '../lib/appearance';
  import PanelSettings from '../lib/PanelSettings.svelte';
  import PhoneSettings from '../lib/PhoneSettings.svelte';
  import WeatherSettings from '../lib/WeatherSettings.svelte';
  import AppearanceSection from '../lib/appearance/AppearanceSection.svelte';
  import ThemesSection from '../lib/appearance/ThemesSection.svelte';
  import FontsPanel from '../lib/appearance/FontsPanel.svelte';

  let fonts = $state<FontEntry[]>([]);
  async function refreshFonts(): Promise<void> {
    try {
      fonts = await loadFonts(agent.api);
    } catch {
      // A list that cannot be read leaves the built-in fonts as the only choices.
      fonts = [];
    }
  }
  $effect(() => {
    if (agent.status === 'ready') void refreshFonts();
  });

  const labels: Record<(typeof THEME_PREFS)[number], MessageKey> = {
    system: 'theme.system',
    paper: 'theme.paper',
    graphite: 'theme.graphite',
    black: 'theme.black'
  };
</script>

<Page title={t('settings.title')} lead={t('settings.lead')}>
  <section class="stack" aria-labelledby="ed-title">
  <h2 id="ed-title">{t('settings.editor')}</h2>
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
  </section>
  {#if agent.status === 'ready'}
    <PanelSettings />
    <PhoneSettings />
    <WeatherSettings />
    <AppearanceSection {fonts} />
    <ThemesSection />
    <FontsPanel {fonts} onchange={refreshFonts} />
  {:else}
    <p class="help">{t('settings.needsAgent')}</p>
  {/if}
  <p class="help">{t('settings.planned')}</p>
</Page>

<style>
  fieldset {
    margin: 0;
    padding: 0 0 var(--space-6);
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
    border: var(--line);
    background: var(--surface);
  }
  label:hover {
    background: var(--surface-raised);
  }
  label.selected {
    border-color: var(--accent);
    font-weight: 600;
    box-shadow: inset 0 -2px 0 var(--accent);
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
  h2 {
    margin: 0;
    font-size: 1rem;
  }
  .help {
    color: var(--text-muted);
  }
</style>
