<script lang="ts">
  import type { ApiClient } from '../api';
  import { t } from '../i18n';
  import { cleanHost, listenAddresses, type WifiStatus, type WifiUpdate } from '../pairing';
  import { reasonOf, wifiErrorText } from './errors';
  import Toggle from './Toggle.svelte';

  let { api, refreshKey }: { api: ApiClient; refreshKey: number } = $props();

  type Load = { kind: 'loading' } | { kind: 'error'; reason: string } | { kind: 'ready'; wifi: WifiStatus };
  let load = $state<Load>({ kind: 'loading' });
  let saving = $state(false);
  let problem = $state('');
  let hostDraft = $state('');
  let hostProblem = $state('');
  let hostInput: HTMLInputElement | undefined = $state();

  async function read(): Promise<void> {
    try {
      load = { kind: 'ready', wifi: await api.getWifi() };
    } catch (error) {
      // A failed refresh keeps the last good status on screen.
      if (load.kind !== 'ready') load = { kind: 'error', reason: reasonOf(error) };
    }
  }

  // Read on open, and again whenever the parent says something changed (a pairing started and turned Wi-Fi on).
  $effect(() => {
    void refreshKey;
    void read();
  });

  async function save(update: WifiUpdate): Promise<boolean> {
    saving = true;
    problem = '';
    try {
      load = { kind: 'ready', wifi: await api.setWifi(update) };
      return true;
    } catch (error) {
      problem = wifiErrorText(error);
      return false;
    } finally {
      saving = false;
    }
  }

  async function addHost(event: Event): Promise<void> {
    event.preventDefault();
    if (load.kind !== 'ready') return;
    const host = cleanHost(hostDraft);
    if (host === null) {
      hostProblem = t('wifi.hosts.invalid');
      hostInput?.focus();
      return;
    }
    if (load.wifi.allowedHosts.includes(host)) {
      hostProblem = t('wifi.hosts.duplicate');
      hostInput?.focus();
      return;
    }
    hostProblem = '';
    if (await save({ allowedHosts: [...load.wifi.allowedHosts, host] })) hostDraft = '';
  }

  async function removeHost(host: string): Promise<void> {
    if (load.kind !== 'ready') return;
    await save({ allowedHosts: load.wifi.allowedHosts.filter((h) => h !== host) });
  }

  function statusLine(wifi: WifiStatus): string {
    if (!wifi.enabled) return t('wifi.state.off');
    if (wifi.running) {
      return wifi.hosts.length > 0
        ? t('wifi.state.listening', { addresses: listenAddresses(wifi.hosts, wifi.port) })
        : t('wifi.state.listeningNoHost', { port: wifi.port ?? 0 });
    }
    return wifi.error !== null ? t('wifi.state.failed', { error: wifi.error }) : t('wifi.state.starting');
  }
</script>

<section class="wifi" aria-labelledby="wifi-title">
  <header>
    <h2 id="wifi-title">{t('wifi.title')}</h2>
    <p class="muted">{t('wifi.lead')}</p>
  </header>

  {#if load.kind === 'loading'}
    <p class="muted" role="status">{t('wifi.loading')}</p>
  {:else if load.kind === 'error'}
    <div class="notice">
      <p class="problem" role="alert">{t('wifi.error', { reason: load.reason })}</p>
      <button type="button" class="btn" onclick={read}>{t('state.retry')}</button>
    </div>
  {:else}
    {@const wifi = load.wifi}
    <Toggle
      label={t('wifi.enable')}
      hint={t('wifi.enable.hint')}
      checked={wifi.enabled}
      disabled={saving}
      onchange={(value) => save({ enabled: value })}
    />
    <p class="state" class:problem={wifi.enabled && !wifi.running && wifi.error !== null} data-testid="wifi-state">
      {statusLine(wifi)}
    </p>

    {#if wifi.checkCode}
      <div class="check">
        <p class="check-title">{t('wifi.check.title')}</p>
        <p class="check-code mono" data-testid="wifi-check">{wifi.checkCode}</p>
        <p class="muted small">{t('wifi.check.body')}</p>
        {#if wifi.fingerprint}
          <details>
            <summary>{t('wifi.fingerprint.show')}</summary>
            <p class="mono fingerprint">{wifi.fingerprint}</p>
          </details>
        {/if}
      </div>
    {/if}

    <Toggle
      label={t('wifi.browser')}
      hint={t('wifi.browser.hint')}
      checked={wifi.browserPanel}
      disabled={saving}
      onchange={(value) => save({ browserPanel: value })}
    />

    <div class="hosts">
      <h3>{t('wifi.hosts.title')}</h3>
      <p class="muted">{t('wifi.hosts.body')}</p>
      {#if wifi.hosts.length > 0}
        <p class="small muted">{t('wifi.hosts.own', { hosts: wifi.hosts.join(', ') })}</p>
      {/if}
      {#if wifi.allowedHosts.length === 0}
        <p class="muted">{t('wifi.hosts.empty')}</p>
      {:else}
        <ul class="host-list">
          {#each wifi.allowedHosts as host (host)}
            <li>
              <span class="mono">{host}</span>
              <button
                type="button"
                class="btn"
                disabled={saving}
                aria-label={t('wifi.hosts.remove', { host })}
                onclick={() => removeHost(host)}
              >
                {t('wifi.hosts.removeShort')}
              </button>
            </li>
          {/each}
        </ul>
      {/if}
      <form class="add" onsubmit={addHost}>
        <label for="wifi-host">{t('wifi.hosts.add.label')}</label>
        <div class="add-row">
          <input
            id="wifi-host"
            class="input mono"
            type="text"
            autocomplete="off"
            spellcheck="false"
            placeholder={t('wifi.hosts.add.placeholder')}
            aria-invalid={hostProblem !== ''}
            aria-describedby="wifi-host-problem"
            bind:this={hostInput}
            bind:value={hostDraft}
            oninput={() => (hostProblem = '')}
          />
          <button type="submit" class="btn" disabled={saving}>{t('wifi.hosts.add')}</button>
        </div>
        <p id="wifi-host-problem" class="small problem" role={hostProblem === '' ? undefined : 'alert'}>{hostProblem}</p>
      </form>
    </div>

    {#if problem !== ''}
      <p class="problem" role="alert">{problem}</p>
    {/if}
  {/if}
</section>

<style>
  .wifi {
    display: grid;
    gap: var(--space-5);
    padding-top: var(--space-6);
    border-top: var(--line);
  }
  header {
    display: grid;
    gap: var(--space-2);
  }
  .muted {
    color: var(--text-muted);
  }
  .small {
    font-size: 0.8125rem;
  }
  .problem {
    color: var(--crit);
    font-weight: 500;
  }
  .notice {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-4);
  }
  .state {
    font-weight: 500;
    overflow-wrap: anywhere;
  }
  .check {
    display: grid;
    gap: var(--space-2);
    padding: var(--space-4) 0;
    border-block: var(--line-soft);
  }
  .check-title {
    font-size: 0.8125rem;
    font-weight: 500;
    color: var(--text-muted);
  }
  .check-code {
    font-size: 1.25rem;
    font-weight: 500;
  }
  .fingerprint {
    overflow-wrap: anywhere;
    padding-top: var(--space-2);
  }
  summary {
    font-size: 0.8125rem;
    min-height: 32px;
  }
  h3 {
    font-size: 0.9375rem;
    font-weight: 600;
  }
  .hosts {
    display: grid;
    gap: var(--space-3);
  }
  .host-list {
    display: grid;
    gap: var(--space-2);
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .host-list li {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-4);
    padding: var(--space-2) 0;
    border-bottom: var(--line-soft);
  }
  .add {
    display: grid;
    gap: var(--space-2);
  }
  .add label {
    font-size: 0.8125rem;
    font-weight: 500;
  }
  .add-row {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-3);
  }
  .add-row .input {
    flex: 1 1 14rem;
    min-width: 0;
  }
</style>
