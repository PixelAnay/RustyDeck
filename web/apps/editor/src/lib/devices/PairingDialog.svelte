<script lang="ts">
  import type { ApiClient } from '../api';
  import { t } from '../i18n';
  import {
    formatCountdown,
    fractionLeft,
    phaseOf,
    remainingMs,
    type PairKind,
    type PairingStart,
    type Phase
  } from '../pairing';
  import { reasonOf } from './errors';
  import Qr from './Qr.svelte';

  // One pairing run: ask the agent for a code, show it, poll until the phone or browser claims it (or the
  // code runs out), then show the result. The code is started on open and cancelled when the dialog goes away.
  let {
    kind,
    api,
    onstarted,
    onclosed
  }: {
    kind: PairKind;
    api: ApiClient;
    /** The agent started a pairing, which also turns Wi-Fi on. */
    onstarted: () => void;
    onclosed: () => void;
  } = $props();

  const POLL_MS = 1500;

  type View =
    | { step: 'starting' }
    | { step: 'error'; text: string }
    | { step: 'live'; start: PairingStart; phase: Phase; claimedName: string };

  let view = $state<View>({ step: 'starting' });
  let now = $state(Date.now());
  let lost = $state(false);
  let cancelling = $state(false);
  let copied = $state<'idle' | 'ok' | 'failed'>('idle');
  let dialog: HTMLDialogElement | undefined = $state();
  let primary: HTMLButtonElement | undefined = $state();

  // Plain variables: they only guard async work and never drive the markup.
  let generation = 0;
  let polling = false;
  let waiting = false;

  async function begin(): Promise<void> {
    const mine = ++generation;
    view = { step: 'starting' };
    lost = false;
    copied = 'idle';
    try {
      const start = await api.startPairing(kind);
      if (mine !== generation) return;
      now = Date.now();
      waiting = true;
      view = { step: 'live', start, phase: 'waiting', claimedName: '' };
      onstarted();
    } catch (error) {
      if (mine !== generation) return;
      waiting = false;
      view = { step: 'error', text: t('pair.start.error', { reason: reasonOf(error) }) };
    }
  }
  void begin();

  function settle(start: PairingStart, phase: Phase, claimedName = ''): void {
    if (view.step !== 'live' || view.start !== start) return;
    waiting = phase === 'waiting';
    view = { step: 'live', start, phase, claimedName };
  }

  async function poll(): Promise<void> {
    if (polling || view.step !== 'live' || view.phase !== 'waiting') return;
    const start = view.start;
    polling = true;
    try {
      const status = await api.getPairingStatus();
      lost = false;
      now = Date.now();
      const phase = phaseOf(status, start.expiresAt, now);
      settle(start, phase, status.result?.state === 'claimed' ? status.result.name : '');
    } catch {
      lost = true;
      now = Date.now();
      // Without the agent the code is useless once its time is up.
      if (now >= start.expiresAt) settle(start, 'expired');
    } finally {
      polling = false;
    }
  }

  // Polling and the countdown run only while a code is waiting to be claimed.
  $effect(() => {
    if (view.step !== 'live' || view.phase !== 'waiting') return;
    const pollTimer = window.setInterval(() => void poll(), POLL_MS);
    const clockTimer = window.setInterval(() => {
      now = Date.now();
    }, 1000);
    return () => {
      window.clearInterval(pollTimer);
      window.clearInterval(clockTimer);
    };
  });

  // A countdown that reached zero asks the agent once more, so a claim in the last second still counts.
  $effect(() => {
    if (view.step === 'live' && view.phase === 'waiting' && now >= view.start.expiresAt) void poll();
  });

  // If the page goes away with a code still waiting, the code is withdrawn.
  $effect(() => {
    return () => {
      generation += 1;
      if (waiting) void api.cancelPairing().catch(() => undefined);
    };
  });

  $effect(() => {
    if (dialog && !dialog.open) dialog.showModal();
  });

  // The result buttons replace the Cancel button that had focus, so focus moves to the new main action.
  $effect(() => {
    if (primary) primary.focus();
  });

  async function cancel(): Promise<void> {
    cancelling = true;
    try {
      await api.cancelPairing();
    } catch {
      // The code runs out by itself in a few minutes. Closing is still what the user asked for.
    }
    waiting = false;
    dialog?.close();
  }

  function requestClose(): void {
    if (view.step === 'live' && view.phase === 'waiting') void cancel();
    else dialog?.close();
  }

  function onEscape(event: Event): void {
    // Escape asks to close. A waiting code is cancelled first, so it cannot be claimed after the dialog is gone.
    event.preventDefault();
    requestClose();
  }

  async function copy(text: string): Promise<void> {
    try {
      await navigator.clipboard.writeText(text);
      copied = 'ok';
    } catch {
      copied = 'failed';
    }
  }

  const title = $derived(kind === 'android' ? t('pair.title.android') : t('pair.title.browser'));
  const shareText = $derived(view.step === 'live' ? (kind === 'android' ? view.start.link : (view.start.url ?? '')) : '');
  const left = $derived(view.step === 'live' ? remainingMs(view.start.expiresAt, now) : 0);
  const share = $derived(
    view.step === 'live' ? Math.round(fractionLeft(view.start.expiresAt, now, view.start.expiresInSecs * 1000) * 100) : 0
  );
</script>

<dialog bind:this={dialog} aria-labelledby="pair-title" oncancel={onEscape} onclose={onclosed}>
  <h2 id="pair-title">{title}</h2>

  {#if view.step === 'starting'}
    <p class="muted" role="status">{t('pair.starting')}</p>
    <div class="actions">
      <button type="button" class="btn" onclick={requestClose}>{t('pair.close')}</button>
    </div>
  {:else if view.step === 'error'}
    <p class="problem" role="alert">{view.text}</p>
    <div class="actions">
      <button type="button" class="btn" onclick={requestClose}>{t('pair.close')}</button>
      <button type="button" class="btn btn-primary" bind:this={primary} onclick={begin}>{t('pair.retry')}</button>
    </div>
  {:else if view.phase === 'waiting'}
    {@const start = view.start}
    <p class="muted">{kind === 'android' ? t('pair.android.step') : t('pair.browser.step')}</p>

    <div class="show">
      {#if kind === 'android' && start.qr !== ''}
        <Qr text={start.qr} />
      {/if}
      <dl class="facts">
        <div>
          <dt>{t('pair.code.label')}</dt>
          <dd class="code mono" data-testid="pair-code">{start.code}</dd>
        </div>
        <div>
          <dt>{t('pair.check.label')}</dt>
          <dd class="check mono" data-testid="pair-check">{start.checkCode}</dd>
          <dd class="muted small">{kind === 'android' ? t('pair.check.body') : t('pair.check.bodyBrowser')}</dd>
        </div>
      </dl>
    </div>

    {#if shareText !== ''}
      <div class="share">
        <label for="pair-share">{kind === 'android' ? t('pair.link.label') : t('pair.url.label')}</label>
        <div class="share-row">
          <input id="pair-share" class="input mono" type="text" readonly value={shareText} />
          <button type="button" class="btn" onclick={() => copy(shareText)}>{t('pair.copy')}</button>
        </div>
        <p class="small muted" role="status">
          {copied === 'ok' ? t('pair.copied') : copied === 'failed' ? t('pair.copy.failed') : ''}
        </p>
      </div>
    {:else if kind === 'browser'}
      <p class="problem" role="alert">{t('pair.url.missing')}</p>
    {/if}

    {#if start.name !== '' || start.hosts.length > 0}
      <p class="muted small">{t('pair.where', { name: start.name, hosts: start.hosts.join(', ') })}</p>
    {/if}

    <div class="countdown">
      <div class="scale" aria-hidden="true" style="--left: {share}%"></div>
      <p class="time mono" data-testid="pair-countdown">{t('pair.expires', { time: formatCountdown(left) })}</p>
    </div>
    {#if lost}
      <p class="problem" role="alert">{t('pair.lost')}</p>
    {/if}

    <div class="actions">
      <button type="button" class="btn" disabled={cancelling} onclick={cancel}>
        {cancelling ? t('pair.cancelling') : t('pair.cancel')}
      </button>
    </div>
  {:else if view.phase === 'claimed'}
    <div role="status" class="result">
      <p class="headline">
        {kind === 'android'
          ? t('pair.result.claimedAndroid', { name: view.claimedName })
          : t('pair.result.claimedBrowser', { name: view.claimedName })}
      </p>
      <p class="muted">{t('pair.result.claimedBody')}</p>
    </div>
    <div class="actions">
      <button type="button" class="btn btn-primary" bind:this={primary} onclick={requestClose}>{t('pair.done')}</button>
    </div>
  {:else}
    {@const phase = view.phase}
    <div role="status" class="result">
      <p class="headline">
        {phase === 'expired'
          ? t('pair.result.expired')
          : phase === 'tooManyAttempts'
            ? t('pair.result.tooMany')
            : t('pair.result.cancelled')}
      </p>
      <p class="muted">
        {phase === 'expired'
          ? t('pair.result.expiredBody')
          : phase === 'tooManyAttempts'
            ? t('pair.result.tooManyBody')
            : t('pair.result.cancelledBody')}
      </p>
    </div>
    <div class="actions">
      <button type="button" class="btn" onclick={requestClose}>{t('pair.close')}</button>
      <button type="button" class="btn btn-primary" bind:this={primary} onclick={begin}>{t('pair.retry')}</button>
    </div>
  {/if}
</dialog>

<style>
  dialog {
    width: min(36rem, calc(100vw - var(--space-5) * 2));
    max-height: calc(100vh - var(--space-5) * 2);
    overflow: auto;
    padding: var(--space-6);
    color: var(--text);
    background: var(--surface-raised);
    border: 1px solid var(--border);
    border-radius: 12px;
    box-shadow: var(--shadow);
  }
  dialog::backdrop {
    background: rgb(0 0 0 / 0.55);
  }
  dialog[open] {
    display: grid;
    gap: var(--space-5);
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
  .show {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-6);
    align-items: flex-start;
  }
  .facts {
    display: grid;
    gap: var(--space-5);
    margin: 0;
    flex: 1 1 14rem;
    min-width: 0;
  }
  .facts div {
    display: grid;
    gap: var(--space-2);
  }
  dt {
    font-size: 0.8125rem;
    font-weight: 500;
    color: var(--text-muted);
  }
  dd {
    margin: 0;
  }
  .code {
    font-size: 2rem;
    line-height: 1.2;
    font-weight: 500;
    letter-spacing: 0.04em;
    overflow-wrap: anywhere;
  }
  .check {
    font-size: 1.25rem;
    font-weight: 500;
  }
  .share {
    display: grid;
    gap: var(--space-2);
  }
  .share label {
    font-size: 0.8125rem;
    font-weight: 500;
  }
  .share-row {
    display: flex;
    gap: var(--space-3);
  }
  .share-row .input {
    flex: 1;
    min-width: 0;
  }
  .share p {
    min-height: 1.5em;
  }
  .countdown {
    display: grid;
    gap: var(--space-2);
  }
  /* The scale line (DESIGN.md section 6): ticks along a hairline, the filled segment is the time left. */
  .scale {
    position: relative;
    height: 10px;
    border-bottom: 1px solid var(--border-strong);
    background: repeating-linear-gradient(to right, var(--border-strong) 0 1px, transparent 1px 10%) bottom / 100% 6px no-repeat;
  }
  .scale::after {
    content: '';
    position: absolute;
    inset-inline-start: 0;
    bottom: -1px;
    width: var(--left);
    height: 3px;
    background: var(--text);
  }
  .time {
    font-variant-numeric: tabular-nums;
  }
  .result {
    display: grid;
    gap: var(--space-2);
  }
  .headline {
    font-size: 1.25rem;
    font-weight: 600;
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: var(--space-3);
  }
</style>
