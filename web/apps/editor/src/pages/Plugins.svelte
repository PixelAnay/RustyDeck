<script lang="ts">
  import Page from '../lib/Page.svelte';
  import { agent } from '../lib/agent.svelte';
  import { ApiError } from '../lib/api';
  import { disablePlugin, enablePlugin, installPlugin, installPluginZip, loadPlugins, removePlugin } from '../lib/automation-api';
  import { reasonOf } from '../lib/devices/errors';
  import { t, type MessageKey } from '../lib/i18n';
  import {
    PLUGIN_ERROR_BY_STATUS,
    canApprove,
    hasNewPermissions,
    reviewLines,
    stateOf,
    type InstallOutcome,
    type PermissionDiff,
    type Plugin,
    type PluginList,
    type PluginState
  } from '../lib/plugins';

  let list = $state<PluginList | null>(null);
  let loadError = $state('');
  let path = $state('');
  let busy = $state(false);
  let message = $state<{ ok: boolean; text: string } | null>(null);
  let reviewing = $state<string | null>(null);
  let removing = $state<string | null>(null);
  let acknowledged = $state(false);
  /** What an update asked for beyond the approved version, kept until the plugin is approved or removed. */
  let diffs = $state<Record<string, PermissionDiff>>({});

  const STATE_LABEL: Record<PluginState, MessageKey> = { disabled: 'pl.state.disabled', enabled: 'pl.state.enabled', changed: 'pl.state.changed' };
  const STATE_TONE: Record<PluginState, string> = { disabled: 'muted', enabled: 'ok', changed: 'crit' };

  const current = $derived(list?.plugins.find((p) => p.id === reviewing) ?? null);

  async function load(): Promise<void> {
    loadError = '';
    try {
      list = await loadPlugins(agent.api);
    } catch (error) {
      loadError = reasonOf(error);
    }
  }
  void load();

  /** The agent's plugin errors are sentences, so the status code picks the plain message and the sentence follows. */
  function describe(error: unknown): string {
    if (error instanceof ApiError) {
      const key = PLUGIN_ERROR_BY_STATUS[error.status];
      const sentence = typeof error.body?.error === 'string' ? error.body.error : '';
      if (key) return sentence && error.status === 422 ? `${t(key)} ${sentence}` : t(key);
    }
    return t('pl.err.generic', { reason: reasonOf(error) });
  }

  async function run<T>(action: () => Promise<T>): Promise<{ value: T } | null> {
    busy = true;
    message = null;
    try {
      const value = await action();
      await load();
      return { value };
    } catch (error) {
      message = { ok: false, text: describe(error) };
      return null;
    } finally {
      busy = false;
    }
  }

  function remember(outcome: InstallOutcome): void {
    if (outcome.updated && hasNewPermissions(outcome.diff)) diffs = { ...diffs, [outcome.id]: outcome.diff };
    message = { ok: true, text: t(outcome.updated ? 'pl.installedUpdate' : 'pl.installed') };
    reviewing = outcome.id;
    acknowledged = false;
  }

  async function install(): Promise<void> {
    const value = path.trim();
    if (value === '') {
      message = { ok: false, text: t('pl.err.path') };
      return;
    }
    const done = await run(() => installPlugin(agent.api, value));
    if (done) {
      path = '';
      remember(done.value);
    }
  }

  async function installZip(event: Event): Promise<void> {
    const input = event.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    input.value = '';
    if (!file) return;
    const done = await run(() => installPluginZip(agent.api, file));
    if (done) remember(done.value);
  }

  function review(p: Plugin): void {
    reviewing = p.id;
    acknowledged = false;
    message = null;
  }

  async function approve(p: Plugin): Promise<void> {
    if (!canApprove(p, acknowledged)) return;
    const done = await run(() => enablePlugin(agent.api, p.id, p.hash));
    if (done) {
      const { [p.id]: _gone, ...rest } = diffs;
      diffs = rest;
      reviewing = null;
      message = { ok: true, text: t('pl.enabled', { name: p.name }) };
    }
  }

  async function remove(p: Plugin): Promise<void> {
    const done = await run(() => removePlugin(agent.api, p.id));
    removing = null;
    if (done && reviewing === p.id) reviewing = null;
  }
</script>

<Page title={t('plugins.title')} lead={t('plugins.lead')}>
  <section class="stack" aria-labelledby="pl-install">
    <h2 id="pl-install">{t('pl.install')}</h2>
    {#if loadError}
      <p class="msg-err" role="alert">{t('auto.err.load', { reason: loadError })} <button type="button" class="btn" onclick={load}>{t('save.retry')}</button></p>
    {:else if !list}
      <p class="hint" role="status">{t('auto.loading')}</p>
    {:else}
      <form class="row" onsubmit={(e) => { e.preventDefault(); void install(); }}>
        <label class="field grow">
          <span>{t('pl.path')}</span>
          <input class="input" type="text" bind:value={path} disabled={busy} placeholder="C:\Users\you\plugins\my-plugin" />
        </label>
        <button type="submit" class="btn btn-primary" disabled={busy}>{t('pl.installButton')}</button>
      </form>
      <label class="field">
        <span>{t('pl.zip')}</span>
        <input class="input" type="file" accept=".zip,application/zip" disabled={busy} onchange={installZip} />
        <span class="hint">{t('pl.zip.help')}</span>
      </label>
      <p class="hint">{t('pl.install.help')}</p>
    {/if}
    {#if message}<p class={message.ok ? 'msg-ok' : 'msg-err'} role="status">{message.text}</p>{/if}
  </section>

  {#if list}
    <section class="stack" aria-labelledby="pl-list">
      <h2 id="pl-list">{t('pl.installedTitle')}</h2>
      {#if list.plugins.length === 0}
        <p class="hint">{t('pl.none')}</p>
      {:else}
        <ul class="items">
          {#each list.plugins as p (p.id)}
            {@const state = stateOf(p)}
            <li>
              <div class="main">
                <strong>{p.name} <span class="hint">{p.version}</span></strong>
                <span class="hint">{p.description}</span>
                {#if p.disabledReason}<span class="msg-err">{p.disabledReason}</span>{:else if state === 'changed'}<span class="msg-err">{t('pl.changed')}</span>{/if}
              </div>
              <div class="row">
                <span class="badge {STATE_TONE[state]}">{t(STATE_LABEL[state])}</span>
                {#if p.running}<span class="badge ok">{t('pl.running')}</span>{/if}
                {#if p.enabled}
                  <button type="button" class="btn" disabled={busy} onclick={() => run(() => disablePlugin(agent.api, p.id))}>{t('pl.disable')}</button>
                {:else}
                  <button type="button" class="btn btn-primary" aria-expanded={reviewing === p.id} onclick={() => review(p)}>{t('pl.review')}</button>
                {/if}
                {#if removing === p.id}
                  <button type="button" class="btn btn-danger" disabled={busy} onclick={() => remove(p)}>{t('pl.removeConfirm')}</button>
                  <button type="button" class="btn" onclick={() => (removing = null)}>{t('auto.cancel')}</button>
                {:else}
                  <button type="button" class="btn btn-danger" disabled={busy} onclick={() => (removing = p.id)}>{t('auto.remove')}</button>
                {/if}
              </div>
            </li>
          {/each}
        </ul>
      {/if}
    </section>
  {/if}

  {#if current}
    {@const diff = diffs[current.id]}
    <section class="review stack" aria-labelledby="pl-review">
      <h2 id="pl-review">{t('pl.reviewTitle', { name: current.name })}</h2>
      <dl>
        <dt>{t('pl.by')}</dt>
        <dd>{current.author || t('pl.unknown')}</dd>
        {#if current.license}
          <dt>{t('pl.license')}</dt>
          <dd>{current.license}</dd>
        {/if}
        <dt>{t('pl.fingerprint')}</dt>
        <dd class="mono">{current.hash}</dd>
        {#if current.widgets.length > 0}
          <dt>{t('pl.widgets')}</dt>
          <dd>{current.widgets.join(', ')}</dd>
        {/if}
      </dl>

      {#if diff && hasNewPermissions(diff)}
        <div class="diff" role="alert">
          <strong>{t('pl.diff.title')}</strong>
          <ul>
            {#if diff.nowRunsCode}<li>{t('pl.diff.code')}</li>{/if}
            {#each diff.addedHosts as host (host)}<li>{t('pl.diff.host', { host })}</li>{/each}
            {#each diff.addedReads as topic (topic)}<li>{t('pl.diff.read', { topic })}</li>{/each}
            {#each diff.addedActions as id (id)}<li>{t('pl.diff.action', { id })}</li>{/each}
          </ul>
        </div>
      {/if}

      <h3>{t('pl.can')}</h3>
      <ul class="lines">
        {#each reviewLines(current) as line, i (i)}
          <li class={line.tone}>{t(line.text, line.params)}</li>
        {/each}
      </ul>
      {#if current.warnings.length > 0}
        <h3>{t('pl.warn.title')}</h3>
        <ul class="lines">
          {#each current.warnings as warning (warning)}<li class="info">{warning}</li>{/each}
        </ul>
      {/if}

      {#if current.runsCode}
        <label class="check">
          <input type="checkbox" bind:checked={acknowledged} />
          <span>{t('pl.ack')}</span>
        </label>
      {/if}
      <div class="row">
        <button type="button" class="btn btn-primary" disabled={busy || !canApprove(current, acknowledged)} onclick={() => approve(current)}>{t('pl.approve')}</button>
        <button type="button" class="btn" onclick={() => (reviewing = null)}>{t('auto.cancel')}</button>
      </div>
    </section>
  {/if}
</Page>

<style>
  section {
    padding-top: var(--space-6);
    border-top: var(--line);
  }
  section:first-child {
    padding-top: 0;
    border-top: 0;
  }
  h2,
  h3 {
    margin: 0;
    font-size: 1rem;
  }
  .grow {
    flex: 1 1 18rem;
  }
  dl {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: var(--space-2) var(--space-5);
    margin: 0;
  }
  dd {
    margin: 0;
    overflow-wrap: anywhere;
  }
  dt {
    color: var(--text-muted);
  }
  .lines {
    margin: 0;
    padding: 0;
    list-style: none;
    display: grid;
    gap: var(--space-2);
  }
  .lines li {
    padding-inline-start: var(--space-4);
    border-inline-start: var(--line);
  }
  .lines li.warn {
    border-inline-start: 1px dotted var(--warn);
  }
  .diff {
    padding: var(--space-4);
    border: 1px dotted var(--warn);
  }
  .diff ul {
    margin: var(--space-2) 0 0;
    padding-inline-start: var(--space-5);
  }
  .check {
    display: inline-flex;
    align-items: flex-start;
    gap: var(--space-3);
    min-height: 44px;
  }
</style>
