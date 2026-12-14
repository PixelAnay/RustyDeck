<script lang="ts">
  import { agent } from '../lib/agent.svelte';
  import { manifestOf } from '../lib/catalog';
  import type { TopicView } from '../lib/hub';
  import { t } from '../lib/i18n';
  import {
    finishFailure,
    finishOnboarding,
    installFailure,
    starters,
    type FailureText
  } from '../lib/onboarding';
  import Page from '../lib/Page.svelte';
  import type { PageTemplate } from '../lib/templates';
  import {
    NEXT_TEXT,
    STEP_LABEL,
    USB_TOPIC,
    checklist,
    parseUsbDevices,
    stepDetail,
    type CheckStep
  } from '../lib/usb';

  type Step = 'connect' | 'look' | 'done';
  const STEPS: readonly Step[] = ['connect', 'look', 'done'];
  const STEP_NAME = {
    connect: 'welcome.step.connect',
    look: 'welcome.step.look',
    done: 'welcome.step.done'
  } as const;

  let step = $state<Step>('connect');
  let heading: HTMLElement | undefined = $state();

  // ---- Step 1: the live USB checklist ----
  let view = $state<TopicView>({ status: 'connecting', data: undefined, gone: null });

  // Watch the topic only while step 1 is on screen, so the agent has no reason to publish it otherwise.
  $effect(() => {
    if (step !== 'connect') return;
    return agent.hub.watch(USB_TOPIC, (v) => {
      view = v;
    });
  });

  const list = $derived(checklist(parseUsbDevices(view.data)));
  const hasReport = $derived(view.data !== undefined);
  const lost = $derived(view.status === 'reconnecting');
  const stepStatusKey = {
    done: 'usb.status.done',
    problem: 'usb.status.problem',
    working: 'usb.status.working',
    blocked: 'usb.status.blocked'
  } as const;

  type ApkState = 'checking' | 'ok' | 'missing' | 'error';
  let apk = $state<ApkState>('checking');

  async function checkApk(): Promise<void> {
    apk = 'checking';
    try {
      apk = (await agent.api.getOnboardingStatus()).apkAvailable ? 'ok' : 'missing';
    } catch {
      apk = 'error';
    }
  }
  void checkApk();

  type InstallState =
    | { kind: 'idle' }
    | { kind: 'installing' }
    | { kind: 'installed' }
    | { kind: 'error'; text: FailureText };
  let install = $state<InstallState>({ kind: 'idle' });

  async function installApp(serial: string): Promise<void> {
    install = { kind: 'installing' };
    try {
      await agent.api.installApp(serial);
      install = { kind: 'installed' };
    } catch (error) {
      install = { kind: 'error', text: installFailure(error) };
    }
  }

  function detail(s: CheckStep): string | null {
    const key = stepDetail(s);
    return key === null ? null : t(key);
  }

  // ---- Step 2: pick a look ----
  const looks = starters();
  const EMPTY = 'empty';
  let selected = $state<string>(looks[0]?.id ?? EMPTY);
  let finishing = $state(false);
  let finishError = $state<FailureText | null>(null);

  const chosen = $derived(looks.find((l) => l.id === selected) ?? null);

  function widgetNames(tpl: PageTemplate): string {
    const names: string[] = [];
    for (const w of tpl.widgets) {
      const m = manifestOf(w.type);
      const name = m ? t(m.name) : w.type;
      if (!names.includes(name)) names.push(name);
    }
    return names.join(', ');
  }

  async function finish(): Promise<void> {
    finishing = true;
    finishError = null;
    try {
      await finishOnboarding(agent.api, chosen);
      agent.markOnboarded();
      step = 'done';
    } catch (error) {
      finishError = finishFailure(error);
    } finally {
      finishing = false;
    }
  }

  // ---- Skip everything ----
  let skipping = $state(false);
  let skipError = $state<FailureText | null>(null);

  async function skipAll(): Promise<void> {
    skipping = true;
    skipError = null;
    try {
      await finishOnboarding(agent.api, null);
      agent.markOnboarded();
      window.location.hash = '#/layout';
    } catch (error) {
      skipError = finishFailure(error);
    } finally {
      skipping = false;
    }
  }

  // Move focus to the new step's heading so keyboard and screen reader users land on it.
  let shown: Step = 'connect';
  $effect(() => {
    if (step !== shown) {
      shown = step;
      queueMicrotask(() => heading?.focus());
    }
  });

  const stepIndex = $derived(STEPS.indexOf(step));
  const deviceName = $derived(list.device ? (list.device.model ?? list.device.serial) : null);
</script>

<Page title={t('welcome.title')} lead={t('welcome.lead')}>
  <div class="bar">
    <ol class="steps" aria-label={t('welcome.steps')}>
      {#each STEPS as s, i (s)}
        <li class:current={s === step} class:past={i < stepIndex} aria-current={s === step ? 'step' : undefined}>
          <span class="n">{i + 1}</span>
          <span>{t(STEP_NAME[s])}</span>
        </li>
      {/each}
    </ol>
    {#if step !== 'done'}
      <div class="skipall">
        <button type="button" class="btn" disabled={skipping || finishing} onclick={skipAll}>
          {skipping ? t('welcome.skipAll.busy') : t('welcome.skipAll')}
        </button>
        {#if skipError}
          <p class="error" role="alert">{t('welcome.skipAll.error')} {t(skipError.key, skipError.params)}</p>
        {/if}
      </div>
    {/if}
  </div>

  {#if step === 'connect'}
    <section class="step" aria-labelledby="step-title">
      <h2 id="step-title" tabindex="-1" bind:this={heading}>{t('welcome.connect.title')}</h2>
      <p class="muted">{t('welcome.connect.lead')}</p>

      {#if view.gone !== null}
        <p class="note" role="alert">{t('welcome.hub.gone', { reason: view.gone })}</p>
      {:else if !hasReport && !lost}
        <p class="note" role="status">{t('welcome.hub.loading')}</p>
      {:else}
        {#if lost}
          <p class="note" role="alert">{t('welcome.hub.lost')}</p>
        {/if}
        {#if deviceName}
          <p class="device">{t('usb.device', { name: deviceName })}</p>
        {/if}
        <ol class="checks" aria-label={t('usb.list')}>
          {#each list.steps as s (s.id)}
            <li class={s.status}>
              <span class="mark" aria-hidden="true"></span>
              <div class="what">
                <p class="label">{t(STEP_LABEL[s.id])}</p>
                {#if detail(s)}<p class="muted">{detail(s)}</p>{/if}
              </div>
              <p class="status">{t(stepStatusKey[s.status])}</p>
            </li>
          {/each}
        </ol>

        <div class="next">
          <p aria-live="polite">
            {t(NEXT_TEXT[list.next.kind], list.next.kind === 'replug' ? { state: list.next.state } : undefined)}
          </p>

          {#if list.next.kind === 'install'}
            {@const serial = list.next.serial}
            {#if apk === 'missing'}
              <p class="muted">{t('install.apk.missing')}</p>
            {:else if apk === 'error'}
              <p class="error">{t('install.apk.error')}</p>
            {:else if apk === 'checking'}
              <p class="muted">{t('install.apk.checking')}</p>
            {/if}
            {#if install.kind === 'installed'}
              <p>{t('install.installed')}</p>
            {/if}
            {#if install.kind === 'error'}
              <p class="error" role="alert">{t(install.text.key, install.text.params)}</p>
            {/if}
            <div class="actions">
              <button
                type="button"
                class="btn btn-primary"
                disabled={apk !== 'ok' || install.kind === 'installing'}
                onclick={() => installApp(serial)}
              >
                {install.kind === 'installing' ? t('install.busy') : t('install.button')}
              </button>
              {#if apk === 'missing' || apk === 'error'}
                <button type="button" class="btn" onclick={checkApk}>{t('install.apk.recheck')}</button>
              {/if}
            </div>
          {/if}
        </div>
      {/if}

      <p class="muted">{t('welcome.connect.other')}</p>

      <div class="actions">
        {#if list.next.kind === 'done'}
          <button type="button" class="btn btn-primary" onclick={() => (step = 'look')}>{t('welcome.next')}</button>
        {:else}
          <button type="button" class="btn" onclick={() => (step = 'look')}>{t('welcome.skipStep')}</button>
        {/if}
      </div>
    </section>
  {:else if step === 'look'}
    <section class="step" aria-labelledby="step-title">
      <h2 id="step-title" tabindex="-1" bind:this={heading}>{t('welcome.look.title')}</h2>
      <p class="muted">{t('welcome.look.lead')}</p>

      <fieldset disabled={finishing}>
        <legend class="visually-hidden">{t('welcome.look.group')}</legend>
        <div class="looks">
          {#each looks as tpl (tpl.id)}
            <label class="look" class:selected={selected === tpl.id}>
              <input type="radio" name="look" value={tpl.id} checked={selected === tpl.id} onchange={() => (selected = tpl.id)} />
              <span
                class="preview"
                role="img"
                aria-label={t('welcome.preview', { name: t(tpl.name), widgets: widgetNames(tpl) })}
              >
                {#each tpl.widgets as w, i (i)}
                  <span
                    class="cell"
                    style:grid-column="{w.at.x + 1} / span {w.at.w}"
                    style:grid-row="{w.at.y + 1} / span {w.at.h}"
                  ></span>
                {/each}
              </span>
              <span class="look-name">{t(tpl.name)}</span>
              <span class="muted">{t(tpl.description)}</span>
            </label>
          {/each}
        </div>
        <label class="empty" class:selected={selected === EMPTY}>
          <input type="radio" name="look" value={EMPTY} checked={selected === EMPTY} onchange={() => (selected = EMPTY)} />
          <span class="look-name">{t('welcome.look.empty.name')}</span>
          <span class="muted">{t('welcome.look.empty.desc')}</span>
        </label>
      </fieldset>

      {#if chosen}<p class="muted">{t('welcome.look.note')}</p>{/if}

      {#if finishError}
        <div class="error" role="alert">
          <p>{t('welcome.look.error')} {t(finishError.key, finishError.params)}</p>
        </div>
      {/if}

      <div class="actions">
        <button type="button" class="btn btn-primary" disabled={finishing} onclick={finish}>
          {#if finishing}{t('welcome.look.busy')}{:else if chosen}{finishError ? t('welcome.retry') : t('welcome.look.use', { name: t(chosen.name) })}{:else}{t('welcome.look.finishEmpty')}{/if}
        </button>
        <button type="button" class="btn" disabled={finishing} onclick={() => (step = 'connect')}>{t('welcome.back')}</button>
      </div>
    </section>
  {:else}
    <section class="step" aria-labelledby="step-title">
      <h2 id="step-title" tabindex="-1" bind:this={heading}>{t('welcome.done.title')}</h2>
      <p class="muted">{t('welcome.done.lead')}</p>
      <div class="actions">
        <a class="btn btn-primary" href="#/layout">{t('welcome.done.layout')}</a>
        <a class="btn" href="#/devices">{t('welcome.done.devices')}</a>
      </div>
    </section>
  {/if}
</Page>

<style>
  .bar {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-start;
    justify-content: space-between;
    gap: var(--space-5);
  }
  .skipall {
    display: grid;
    gap: var(--space-3);
    justify-items: end;
  }

  /* Scale line: a hairline with one tick per step, the current step's tick is taller. */
  .steps {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-6);
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .steps li {
    position: relative;
    display: flex;
    align-items: baseline;
    gap: var(--space-3);
    padding-bottom: var(--space-4);
    color: var(--text-muted);
    border-bottom: 1px solid var(--border-strong);
  }
  .steps li::after {
    content: '';
    position: absolute;
    inset-inline-start: 0;
    bottom: 0;
    width: 1px;
    height: 6px;
    background: var(--border-strong);
  }
  .steps li.current {
    color: var(--text);
    font-weight: 600;
  }
  .steps li.current::after {
    width: 2px;
    height: 12px;
    background: var(--accent);
  }
  .n {
    font-variant-numeric: tabular-nums;
  }

  .step {
    display: grid;
    gap: var(--space-5);
  }
  .step h2:focus {
    outline: none;
  }
  .muted {
    color: var(--text-muted);
  }
  .note {
    padding: var(--space-4);
    background: var(--surface);
    border: 1px dashed var(--border-strong);
    border-radius: var(--radius-card);
  }
  .error {
    color: var(--crit);
  }
  .device {
    font-weight: 600;
  }

  .checks {
    display: grid;
    margin: 0;
    padding: 0;
    list-style: none;
    border-top: 1px solid var(--border);
  }
  .checks li {
    display: grid;
    grid-template-columns: auto 1fr auto;
    align-items: start;
    gap: var(--space-4);
    padding: var(--space-4) 0;
    border-bottom: 1px solid var(--border);
  }
  .mark {
    width: 12px;
    height: 12px;
    margin-top: var(--space-3);
    border: 2px solid var(--text-muted);
    border-radius: 2px;
  }
  .done .mark {
    background: var(--ok);
    border-color: var(--ok);
  }
  .problem .mark {
    border-color: var(--crit);
    border-style: double;
    border-width: 4px;
  }
  .working .mark {
    border-color: var(--warn);
    border-style: dashed;
  }
  .label {
    font-weight: 600;
  }
  .status {
    color: var(--text-muted);
    font-size: 0.8125rem;
    text-align: end;
  }
  .blocked .label {
    color: var(--text-muted);
    font-weight: 500;
  }

  .next {
    display: grid;
    gap: var(--space-4);
    padding: var(--space-5);
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--radius-card);
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-3);
  }
  a.btn {
    text-decoration: none;
  }
  a.btn:not(.btn-primary) {
    color: var(--text);
  }
  a.btn-primary {
    color: var(--accent-contrast);
  }

  fieldset {
    display: grid;
    gap: var(--space-5);
    min-width: 0;
    margin: 0;
    padding: 0;
    border: 0;
  }
  .looks {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(14rem, 1fr));
    gap: var(--space-5);
  }
  .look,
  .empty {
    position: relative;
    display: grid;
    gap: var(--space-3);
    align-content: start;
    min-width: 0;
    padding: var(--space-4);
    background: var(--surface);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-card);
  }
  .empty {
    grid-template-columns: auto 1fr;
    align-items: baseline;
    column-gap: var(--space-4);
    padding: var(--space-3) var(--space-4);
    border-radius: var(--radius-control);
    background: transparent;
  }
  .empty .muted {
    grid-column: 1 / -1;
  }
  .look:hover,
  .empty:hover {
    background: var(--surface-raised);
  }
  .selected {
    border-color: var(--text);
    box-shadow: inset 0 -2px 0 var(--text);
  }
  .selected .look-name {
    font-weight: 700;
  }
  /* The radio is the control; it covers the card and the card draws the focus ring. */
  input[type='radio'] {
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
  .look-name {
    font-weight: 600;
  }
  .preview {
    display: grid;
    grid-template-columns: repeat(12, 1fr);
    grid-template-rows: repeat(6, 1fr);
    gap: 2px;
    aspect-ratio: 2 / 1;
    padding: 2px;
    background: var(--bg);
    border: 1px solid var(--border);
    border-radius: var(--radius-control);
  }
  .cell {
    background: var(--border-strong);
    border-radius: 1px;
  }

  @media (max-width: 640px) {
    .skipall {
      justify-items: start;
    }
    .checks li {
      grid-template-columns: auto 1fr;
    }
    .status {
      grid-column: 2;
      text-align: start;
    }
  }
</style>
