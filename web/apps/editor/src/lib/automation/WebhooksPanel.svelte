<script lang="ts">
  import { agent } from '../agent.svelte';
  import { createWebhookKey, loadWebhooks, setWebhook } from '../automation-api';
  import { reasonOf } from '../devices/errors';
  import { t } from '../i18n';
  import Toggle from '../devices/Toggle.svelte';
  import { KEY_PATTERN, ageText, buildExamples, type WebhookState } from '../webhooks';

  let hooks = $state<WebhookState | null>(null);
  let loadError = $state('');
  let actionError = $state('');
  let now = $state(Date.now());
  let exampleKey = $state('build_status');
  let copied = $state('');

  const keyOk = $derived(KEY_PATTERN.test(exampleKey));
  // The loopback address is where local programs reach the agent. Remote callers use the Wi-Fi address from Devices.
  const base = 'http://127.0.0.1:47600';
  const examples = $derived(buildExamples(base, keyOk ? exampleKey : 'build_status', hooks?.requireKey ?? false));

  async function load(): Promise<void> {
    loadError = '';
    try {
      hooks = await loadWebhooks(agent.api);
      now = Date.now();
    } catch (error) {
      loadError = reasonOf(error);
    }
  }
  void load();

  async function change(change: { requireKey?: boolean; lanEnabled?: boolean }): Promise<void> {
    actionError = '';
    try {
      hooks = await setWebhook(agent.api, change);
    } catch (error) {
      actionError = t('auto.err.save', { reason: reasonOf(error) });
    }
  }

  // The new key is shown once, here, and dropped when the screen is left. The agent keeps only a hash.
  let newKey = $state('');
  let keyBusy = $state(false);
  async function makeKey(): Promise<void> {
    keyBusy = true;
    actionError = '';
    try {
      newKey = await createWebhookKey(agent.api);
      hooks = await loadWebhooks(agent.api);
    } catch (error) {
      actionError = t('auto.err.save', { reason: reasonOf(error) });
    } finally {
      keyBusy = false;
    }
  }

  async function copy(id: string, code: string): Promise<void> {
    try {
      await navigator.clipboard.writeText(code);
      copied = id;
    } catch {
      // Clipboard access can be refused. The text stays selectable on the page.
      copied = '';
    }
  }
</script>

<div class="stack">
  <p class="hint">{t('wh.lead')}</p>

  {#if loadError}
    <p class="msg-err" role="alert">{t('auto.err.load', { reason: loadError })} <button type="button" class="btn" onclick={load}>{t('save.retry')}</button></p>
  {:else if !hooks}
    <p class="hint" role="status">{t('auto.loading')}</p>
  {:else}
    <section class="stack" aria-labelledby="wh-values">
      <div class="row head">
        <h3 id="wh-values">{t('wh.values')}</h3>
        <button type="button" class="btn" onclick={load}>{t('wh.refresh')}</button>
      </div>
      {#if hooks.values.length === 0}
        <p class="hint">{t('wh.noValues')}</p>
      {:else}
        <ul class="items">
          {#each hooks.values as v (v.key)}
            <li>
              <div class="main">
                <code>{v.key}</code>
                <span class="value">{v.value}</span>
              </div>
              <span class="hint">{ageText(v.updatedAt, now)}</span>
            </li>
          {/each}
        </ul>
      {/if}
    </section>

    <section class="stack" aria-labelledby="wh-examples">
      <h3 id="wh-examples">{t('wh.examples')}</h3>
      <label class="field">
        <span>{t('wh.keyName')}</span>
        <input class="input mono" type="text" bind:value={exampleKey} aria-invalid={!keyOk} />
        <span class="hint">{keyOk ? t('wh.keyName.help') : t('wh.keyName.bad')}</span>
      </label>
      {#each examples as ex (ex.id)}
        <div class="stack tight">
          <div class="row head">
            <h4>{t(ex.title)}</h4>
            <button type="button" class="btn" onclick={() => copy(ex.id, ex.code)}>{copied === ex.id ? t('wh.copied') : t('wh.copy')}</button>
          </div>
          <pre class="code" aria-label={t(ex.title)}>{ex.code}</pre>
        </div>
      {/each}
      <p class="hint">{t('wh.homeassistant.note')}</p>
    </section>

    <section class="stack" aria-labelledby="wh-security">
      <h3 id="wh-security">{t('wh.security')}</h3>
      <Toggle label={t('wh.lan')} hint={t('wh.lan.help')} checked={hooks.lanEnabled} onchange={(v) => change({ lanEnabled: v })} />
      <Toggle label={t('wh.requireKey')} hint={t('wh.requireKey.help')} checked={hooks.requireKey} onchange={(v) => change({ requireKey: v })} />
      <p class="hint">{hooks.keySet ? t('wh.keySet') : t('wh.keyMissing')}</p>
      <div class="row">
        <button type="button" class="btn" disabled={keyBusy} onclick={makeKey}>{hooks.keySet ? t('wh.newKey.replace') : t('wh.newKey')}</button>
      </div>
      {#if newKey}
        <div class="stack tight" role="status">
          <p><strong>{t('wh.key.once')}</strong></p>
          <pre class="code">{newKey}</pre>
          <div class="row">
            <button type="button" class="btn" onclick={() => copy('key', newKey)}>{copied === 'key' ? t('wh.copied') : t('wh.copy')}</button>
            <button type="button" class="btn" onclick={() => (newKey = '')}>{t('wh.key.hide')}</button>
          </div>
        </div>
      {/if}
      {#if actionError}<p class="msg-err" role="alert">{actionError}</p>{/if}
    </section>
  {/if}
</div>

<style>
  h3,
  h4 {
    margin: 0;
    font-size: 1rem;
  }
  h4 {
    font-weight: 500;
  }
  .head {
    justify-content: space-between;
  }
  .tight {
    gap: var(--space-2);
  }
  .value {
    overflow-wrap: anywhere;
  }
</style>
