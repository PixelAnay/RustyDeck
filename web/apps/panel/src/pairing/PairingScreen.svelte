<script lang="ts">
  import { onDestroy } from 'svelte';
  import type { Translate } from '@rustydeck/sdk';
  import { claimPairing, type ClaimError, type ClaimResult } from './claim';
  import { caretAfter, countBefore, formatCode, isCompleteCode } from './code';

  let { t, reason = 'unpaired', claim = claimPairing, onpaired }: {
    t: Translate;
    reason?: 'unpaired' | 'revoked';
    claim?: (code: string) => Promise<ClaimResult>;
    onpaired: () => void;
  } = $props();

  let value = $state('');
  let busy = $state(false);
  let error = $state<ClaimError | null>(null);
  let waitLeft = $state(0);
  let done = $state<{ name: string; checkCode: string | null } | null>(null);
  let timer: ReturnType<typeof setInterval> | undefined;

  const complete = $derived(isCompleteCode(value));
  const locked = $derived(waitLeft > 0);
  const message = $derived.by(() => {
    if (!error) return '';
    if (error === 'locked') return t('pair.error.locked', { n: waitLeft > 0 ? waitLeft : 1 });
    if (error === 'rate_limited') return waitLeft > 0 ? t('pair.error.rate_limited', { n: waitLeft }) : t('pair.error.rate_limited_unknown');
    return t(`pair.error.${error}`);
  });

  function oninput(e: Event): void {
    const el = e.currentTarget as HTMLInputElement;
    const before = countBefore(el.value, el.selectionStart ?? el.value.length);
    value = formatCode(el.value);
    el.value = value;
    const at = caretAfter(value, before);
    el.setSelectionRange(at, at);
    if (error && error !== 'locked' && error !== 'rate_limited') error = null;
  }

  function startWait(sec: number): void {
    clearInterval(timer);
    waitLeft = sec;
    timer = setInterval(() => {
      waitLeft -= 1;
      if (waitLeft <= 0) {
        clearInterval(timer);
        waitLeft = 0;
        error = null;
      }
    }, 1000);
  }

  async function submit(e: Event): Promise<void> {
    e.preventDefault();
    if (busy || locked || !complete) return;
    busy = true;
    error = null;
    const r = await claim(value);
    busy = false;
    if (r.ok) {
      done = { name: r.name, checkCode: r.checkCode };
      return;
    }
    error = r.error;
    if (r.retryAfterSec) startWait(r.retryAfterSec);
  }

  onDestroy(() => clearInterval(timer));
</script>

<main class="pair">
  {#if done}
    <h1>{done.name ? t('pair.done.title', { name: done.name }) : t('pair.done.titleNoName')}</h1>
    {#if done.checkCode}<p class="check">{t('pair.done.check', { code: done.checkCode })}</p>{/if}
    <button class="btn primary" type="button" onclick={onpaired}>{t('pair.done.open')}</button>
  {:else}
    <h1>{t('pair.title')}</h1>
    {#if reason === 'revoked'}<p class="why" role="status">{t('pair.revoked')}</p>{/if}
    <p class="intro">{t('pair.intro')}</p>
    <form onsubmit={submit} novalidate>
      <label for="pair-code">{t('pair.label')}</label>
      <input id="pair-code" class="code mono" type="text" inputmode="text" autocomplete="off" autocapitalize="characters" autocorrect="off" spellcheck="false"
        placeholder="ABCD-EFGH" {value} {oninput} aria-invalid={error ? 'true' : 'false'} aria-describedby={error ? 'pair-hint pair-error' : 'pair-hint'} disabled={busy} />
      <p id="pair-hint" class="hint">{t('pair.hint')}</p>
      {#if message}<p id="pair-error" class="error" role="alert">{message}</p>{/if}
      <button class="btn primary" type="submit" aria-busy={busy ? 'true' : 'false'} disabled={busy || locked || !complete}>{busy ? t('pair.busy') : t('pair.submit')}</button>
    </form>
  {/if}
</main>

<style>
  /* Scrolls inside the shell so a short landscape phone can still reach the button; the column stays narrow on wide screens. */
  .pair { height: 100%; overflow-y: auto; display: flex; flex-direction: column; justify-content: center; gap: var(--space-5);
    width: 100%; max-width: 26rem; margin-inline: auto; padding: var(--space-6) var(--space-5); }
  h1 { margin: 0; font-size: var(--fs-value); font-weight: 600; }
  p { margin: 0; font-size: var(--fs-body); overflow-wrap: anywhere; }
  .intro, .hint { color: var(--text-muted); }
  .hint { font-size: var(--fs-label); margin-top: var(--space-2); }
  .why { padding: var(--space-4); background: var(--surface-raised); border: 1px solid var(--border); border-radius: var(--radius-control); }
  form { display: flex; flex-direction: column; gap: var(--space-3); }
  label { font-size: var(--fs-label); font-weight: 500; }
  .code { min-height: 56px; padding: 0 var(--space-4); font-size: var(--fs-value); letter-spacing: 0.08em; text-align: center; text-transform: uppercase;
    background: var(--surface); border: 1px solid var(--border); border-radius: var(--radius-control); }
  .code::placeholder { color: var(--text-muted); opacity: 1; }
  .code[aria-invalid='true'] { border-color: var(--crit); }
  .code:disabled { color: var(--text-muted); cursor: not-allowed; }
  .error { color: var(--text); padding: var(--space-3) var(--space-4); background: var(--surface-raised); border: 1px solid var(--crit); border-radius: var(--radius-control); }
  .check { font-variant-numeric: tabular-nums; }
  form .btn { margin-top: var(--space-3); }
</style>
