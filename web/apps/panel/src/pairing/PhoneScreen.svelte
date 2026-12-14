<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import { Icon } from '@rustydeck/ui';
  import type { Translate } from '@rustydeck/sdk';
  import { useStore } from '../widgets/use.svelte';
  import { checkHost, createPairController, parsePcs, withMessages, type HostError, type PairEvent, type Pc, type PhoneNative } from './phone';
  import english from './phone.en.json';

  let { t: baseT, bridge, reason = 'manual', canClose = true, initial = null, onclose, onpaired }: {
    t: Translate;
    bridge: PhoneNative;
    /** `removed`: the PC dropped this phone, so say so above the pairing form. */
    reason?: 'manual' | 'removed';
    canClose?: boolean;
    /** A pairing report that opened this screen (deep link). */
    initial?: PairEvent | null;
    onclose: () => void;
    /** The user finished pairing and wants the panel. */
    onpaired: () => void;
  } = $props();

  const t = withMessages(baseT, english);
  const pairing = createPairController(bridge, window, initial);
  const pair = useStore(pairing.state);
  let pcs = $state.raw<Pc[]>(parsePcs(safePcs()));
  let link = $state('');

  /** One row action at a time: adding an address or confirming a forget. */
  let open = $state.raw<{ id: string; kind: 'host' | 'forget' } | null>(null);
  let hostText = $state('');
  let hostError = $state<HostError | 'refused' | null>(null);
  let rowNote = $state.raw<{ id: string; text: string } | null>(null);

  function safePcs(): string | unknown[] {
    try {
      return bridge.pcs();
    } catch {
      return '[]';
    }
  }
  const refresh = (): void => {
    pcs = parsePcs(safePcs());
  };

  onMount(() => document.getElementById('phone-h')?.focus());
  // A new inline form or confirmation takes focus (the forget confirmation starts on the safe answer).
  $effect(() => {
    if (open) setTimeout(() => document.querySelector<HTMLElement>('[data-autofocus]')?.focus(), 0);
  });
  onDestroy(() => pairing.stop());

  $effect(() => {
    if (pair.value.phase === 'paired') refresh();
  });

  const busy = $derived(pair.value.phase === 'pairing');
  const paired = $derived(pair.value.phase === 'paired' ? (pcs.find((p) => p.id === pair.value.pcId) ?? null) : null);

  function submit(e: Event): void {
    e.preventDefault();
    if (busy || !link.trim()) return;
    pairing.submit(link);
  }

  function use(pc: Pc): void {
    let ok = false;
    try {
      ok = bridge.selectPc(pc.id) !== false;
    } catch {
      ok = false;
    }
    rowNote = ok ? null : { id: pc.id, text: t('native.pcs.useFailed') };
    refresh();
  }

  function startHost(pc: Pc): void {
    open = { id: pc.id, kind: 'host' };
    hostText = '';
    hostError = null;
    rowNote = null;
  }

  function addHost(e: Event, pc: Pc): void {
    e.preventDefault();
    const r = checkHost(hostText);
    if (!r.ok) {
      hostError = r.error;
      return;
    }
    let ok = false;
    try {
      ok = bridge.addPcHost(pc.id, r.host);
    } catch {
      ok = false;
    }
    if (!ok) {
      hostError = 'refused';
      return;
    }
    open = null;
    rowNote = { id: pc.id, text: t('native.pcs.hostAdded', { host: r.host }) };
    refresh();
  }

  function forget(pc: Pc): void {
    let ok = false;
    try {
      ok = bridge.forgetPc(pc.id);
    } catch {
      ok = false;
    }
    open = null;
    rowNote = ok ? null : { id: pc.id, text: t('native.pcs.forgetFailed') };
    refresh();
  }

  function keydown(e: KeyboardEvent): void {
    if (e.key !== 'Escape') return;
    e.preventDefault();
    if (open) open = null;
    else if (canClose) onclose();
  }

</script>

<svelte:window onkeydown={keydown} />

<main class="phone">
  <header>
    <h1 id="phone-h" tabindex="-1">{t('native.phone.title')}</h1>
    {#if canClose}<button class="btn quiet" type="button" aria-label={t('native.phone.close')} onclick={onclose}><Icon name="x" /></button>{/if}
  </header>
  {#if reason === 'removed'}<p class="why" role="status">{t('native.phone.removed')}</p>{/if}

  <div class="cols">
    {#if pcs.length > 0}
      <section aria-labelledby="pcs-h">
        <h2 id="pcs-h">{t('native.pcs.title')}</h2>
        <ul class="pcs">
          {#each pcs as pc (pc.id)}
            <li class="pc">
              <div class="pc-head">
                <span class="pc-name">{pc.name}</span>
                {#if pc.current}<span class="chip">{t('native.pcs.current')}</span>{/if}
              </div>
              <p class="pc-hosts mono">{pc.hosts.length > 0 ? pc.hosts.join(', ') : t('native.pcs.noHosts')}</p>
              {#if pc.checkCode}<p class="pc-check">{t('native.pcs.check', { code: pc.checkCode })}</p>{/if}

              {#if open && open.id === pc.id && open.kind === 'host'}
                <form class="inline" onsubmit={(e) => addHost(e, pc)} novalidate>
                  <label for={`host-${pc.id}`}>{t('native.host.label')}</label>
                  <input id={`host-${pc.id}`} class="field mono" type="text" inputmode="url" autocomplete="off" autocapitalize="none" autocorrect="off" spellcheck="false"
                    placeholder={t('native.host.placeholder')} value={hostText} oninput={(e) => (hostText = e.currentTarget.value)} aria-invalid={hostError ? 'true' : 'false'} aria-describedby={hostError ? `host-err-${pc.id}` : undefined} data-autofocus />
                  {#if hostError}<p class="error" id={`host-err-${pc.id}`} role="alert">{t(`native.host.error.${hostError}`)}</p>{/if}
                  <div class="actions">
                    <button class="btn" type="submit">{t('native.host.save')}</button>
                    <button class="btn quiet" type="button" onclick={() => (open = null)}>{t('native.host.cancel')}</button>
                  </div>
                </form>
              {:else if open && open.id === pc.id && open.kind === 'forget'}
                <div class="inline" role="alertdialog" aria-labelledby={`forget-${pc.id}`}>
                  <p id={`forget-${pc.id}`}>{t('native.forget.ask', { name: pc.name })}</p>
                  <div class="actions">
                    <button class="btn danger" type="button" onclick={() => forget(pc)}>{t('native.forget.yes')}</button>
                    <button class="btn" type="button" onclick={() => (open = null)} data-autofocus>{t('native.forget.no')}</button>
                  </div>
                </div>
              {:else}
                <div class="actions">
                  {#if !pc.current}<button class="btn" type="button" onclick={() => use(pc)}>{t('native.pcs.use')}</button>{/if}
                  <button class="btn" type="button" onclick={() => startHost(pc)}>{t('native.pcs.addHost')}</button>
                  <button class="btn danger" type="button" onclick={() => (open = { id: pc.id, kind: 'forget' })}>{t('native.pcs.forget')}</button>
                </div>
              {/if}
              {#if rowNote && rowNote.id === pc.id}<p class="note" role="status">{rowNote.text}</p>{/if}
            </li>
          {/each}
        </ul>
      </section>
    {/if}

    <section aria-labelledby="pair-h">
      <h2 id="pair-h">{pcs.length > 0 ? t('native.pair.titleAnother') : t('native.pair.title')}</h2>
      {#if pcs.length === 0}<p class="muted">{t('native.pcs.empty')}</p>{/if}
      {#if pair.value.phase === 'paired'}
        <div class="done" role="status">
          <p class="done-title">{paired ? t('native.pair.done', { name: paired.name }) : t('native.pair.doneNoName')}</p>
          {#if paired && paired.checkCode}<p>{t('native.pcs.check', { code: paired.checkCode })}</p>{/if}
          <button class="btn primary" type="button" onclick={onpaired}>{t('native.pair.open')}</button>
        </div>
      {:else}
        <form onsubmit={submit} novalidate>
          <label for="pair-link">{t('native.pair.label')}</label>
          <textarea id="pair-link" class="field mono" rows="3" autocomplete="off" autocapitalize="none" autocorrect="off" spellcheck="false"
            placeholder="rustydeck://pair?..." value={link} oninput={(e) => (link = e.currentTarget.value)} disabled={busy} aria-invalid={pair.value.phase === 'failed' ? 'true' : 'false'}
            aria-describedby={pair.value.phase === 'failed' ? 'pair-hint pair-err' : 'pair-hint'}></textarea>
          <p id="pair-hint" class="hint">{t('native.pair.hint')}</p>
          {#if pair.value.phase === 'failed' && pair.value.failure}
            <div id="pair-err" class="error" role="alert"><p>{t(`native.pair.error.${pair.value.failure}.what`)}</p><p class="next">{t(`native.pair.error.${pair.value.failure}.next`)}</p></div>
          {/if}
          {#if pair.value.phase === 'scanning'}<p class="note" role="status">{t('native.pair.scanning')}</p>{/if}
          {#if pair.value.noScanner}<p class="note" role="status">{t('native.pair.noScanner')}</p>{/if}
          <div class="actions">
            <button class="btn primary" type="submit" aria-busy={busy ? 'true' : 'false'} disabled={busy || !link.trim()}>{busy ? t('native.pair.busy') : t('native.pair.submit')}</button>
            <button class="btn" type="button" disabled={busy} onclick={() => pairing.scan()}>{t('native.pair.scan')}</button>
          </div>
        </form>
      {/if}
    </section>
  </div>
</main>

<style>
  /* One column on a phone; at 40rem and wider the PC list and the pairing form sit side by side. */
  .phone { height: 100%; overflow-y: auto; display: flex; flex-direction: column; gap: var(--space-5); width: 100%; max-width: 56rem; margin-inline: auto; padding: var(--space-5); }
  header { display: flex; align-items: center; justify-content: space-between; gap: var(--space-3); }
  h1 { margin: 0; font-size: var(--fs-value); font-weight: 600; }
  h1:focus { outline: none; }
  h2 { margin: 0 0 var(--space-3); font-size: var(--fs-title); font-weight: 600; }
  p { margin: 0; font-size: var(--fs-body); overflow-wrap: anywhere; }
  .cols { display: grid; grid-template-columns: minmax(0, 1fr); gap: var(--space-6); align-items: start; }
  @media (min-width: 40rem) { .cols:has(> section + section) { grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); } }
  .muted, .hint { color: var(--text-muted); }
  .hint { font-size: var(--fs-label); }
  .why { padding: var(--space-4); background: var(--surface-raised); border: 1px solid var(--border); border-radius: var(--radius-control); }
  .pcs { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: var(--gap); }
  .pc { display: flex; flex-direction: column; gap: var(--space-3); padding: var(--pad); background: var(--surface); border: 1px solid var(--border); border-radius: var(--radius-widget); }
  .pc-head { display: flex; align-items: center; justify-content: space-between; gap: var(--space-3); }
  .pc-name { font-size: var(--fs-title); font-weight: 600; overflow-wrap: anywhere; }
  .chip { flex: none; padding: var(--space-1) var(--space-3); border: 1px solid var(--text); border-radius: 4px; font-size: var(--fs-label); font-weight: 500; }
  .pc-hosts { color: var(--text-muted); font-size: var(--fs-label); }
  .pc-check { font-size: var(--fs-label); color: var(--text-muted); font-variant-numeric: tabular-nums; }
  form, .inline { display: flex; flex-direction: column; gap: var(--space-3); }
  label { font-size: var(--fs-label); font-weight: 500; }
  .field { width: 100%; padding: var(--space-3) var(--space-4); font-size: var(--fs-body); background: var(--bg); border: 1px solid var(--border); border-radius: var(--radius-control); }
  input.field { min-height: 44px; }
  textarea.field { resize: vertical; min-height: 5rem; }
  .field::placeholder { color: var(--text-muted); opacity: 1; }
  .field[aria-invalid='true'] { border-color: var(--crit); }
  .field:disabled { color: var(--text-muted); cursor: not-allowed; }
  .actions { display: flex; flex-wrap: wrap; gap: var(--space-3); }
  .error { display: flex; flex-direction: column; gap: var(--space-2); padding: var(--space-3) var(--space-4); background: var(--surface-raised); border: 1px solid var(--crit); border-radius: var(--radius-control); }
  .next { color: var(--text-muted); }
  .note { color: var(--text-muted); }
  .done { display: flex; flex-direction: column; align-items: flex-start; gap: var(--space-3); }
  .done-title { font-size: var(--fs-title); font-weight: 600; }
</style>
