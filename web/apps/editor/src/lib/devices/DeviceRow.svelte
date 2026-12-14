<script lang="ts">
  import { tick } from 'svelte';
  import type { ApiClient } from '../api';
  import { t } from '../i18n';
  import {
    NAME_MAX,
    cleanName,
    isValidProfile,
    relativeTime,
    type PairedDevice
  } from '../pairing';
  import { deviceErrorText } from './errors';

  let {
    device,
    api,
    profiles,
    now,
    onchanged,
    onrevoked
  }: {
    device: PairedDevice;
    api: ApiClient;
    /** Profile names already in use, for the select. */
    profiles: string[];
    now: number;
    onchanged: (device: PairedDevice) => void;
    onrevoked: (id: string) => void;
  } = $props();

  type Mode = 'view' | 'rename' | 'revoke';
  let mode = $state<Mode>('view');
  let busy = $state(false);
  let error = $state('');
  let draft = $state('');
  let draftInvalid = $state(false);
  let renameInput: HTMLInputElement | undefined = $state();
  let revokeButton: HTMLButtonElement | undefined = $state();
  let renameButton: HTMLButtonElement | undefined = $state();
  let keepButton: HTMLButtonElement | undefined = $state();

  // The layout profile select. "new" opens a name field, because the agent accepts any valid profile name.
  const NEW = '\u0000new';
  let choosingNew = $state(false);
  let newProfile = $state('');
  let newProfileInvalid = $state(false);
  let profileSelect: HTMLSelectElement | undefined = $state();
  let newProfileInput: HTMLInputElement | undefined = $state();

  const options = $derived(
    device.layoutProfile !== null && !profiles.includes(device.layoutProfile)
      ? [...profiles, device.layoutProfile].sort()
      : profiles
  );

  const status = $derived<'blocked' | 'online' | 'offline'>(device.blocked ? 'blocked' : device.online ? 'online' : 'offline');
  const stateWord = $derived(
    status === 'blocked' ? t('devices.status.blocked') : status === 'online' ? t('devices.status.online') : t('devices.status.offline')
  );
  const seen = $derived.by(() => {
    const rel = relativeTime(device.lastSeen, now);
    return rel === null ? t('devices.lastSeen.never') : t('devices.lastSeen', { when: t(rel.key, { n: rel.n }) });
  });
  const details = $derived(
    [
      t(`devices.kind.${device.kind}`),
      device.info.model ? t('devices.info.model', { value: device.info.model }) : null,
      device.info.os && device.kind === 'android' ? t('devices.info.os', { value: device.info.os }) : null,
      device.info.app ? t('devices.info.app', { value: device.info.app }) : null
    ].filter((x): x is string => x !== null)
  );

  async function run(work: () => Promise<void>): Promise<boolean> {
    busy = true;
    error = '';
    try {
      await work();
      return true;
    } catch (e) {
      error = deviceErrorText(e);
      return false;
    } finally {
      busy = false;
    }
  }

  function startRename(): void {
    draft = device.name;
    draftInvalid = false;
    error = '';
    mode = 'rename';
    queueMicrotask(() => renameInput?.select());
  }

  async function saveRename(event: Event): Promise<void> {
    event.preventDefault();
    const name = cleanName(draft);
    if (name === null) {
      draftInvalid = true;
      renameInput?.focus();
      return;
    }
    const ok = await run(async () => {
      onchanged(await api.renameDevice(device.id, name));
    });
    if (ok) await leave('rename');
  }

  /** Back to the plain row, with focus on the button that opened the step. */
  async function leave(from: 'rename' | 'revoke'): Promise<void> {
    mode = 'view';
    await tick();
    (from === 'rename' ? renameButton : revokeButton)?.focus();
  }

  function onRenameKey(event: KeyboardEvent): void {
    if (event.key === 'Escape') {
      event.preventDefault();
      void leave('rename');
    }
  }

  async function toggleBlock(): Promise<void> {
    const block = !device.blocked;
    await run(async () => {
      onchanged(await api.blockDevice(device.id, block));
    });
  }

  function askRevoke(): void {
    error = '';
    mode = 'revoke';
    void tick().then(() => keepButton?.focus());
  }

  async function revoke(): Promise<void> {
    const ok = await run(async () => {
      await api.revokeDevice(device.id);
    });
    if (ok) onrevoked(device.id);
  }

  async function setProfile(profile: string | null): Promise<void> {
    const ok = await run(async () => {
      onchanged(await api.setDeviceLayout(device.id, profile));
    });
    if (ok) {
      choosingNew = false;
      newProfile = '';
    }
  }

  function onProfileChange(): void {
    const value = profileSelect?.value ?? '';
    if (value === NEW) {
      choosingNew = true;
      newProfileInvalid = false;
      queueMicrotask(() => newProfileInput?.focus());
      return;
    }
    choosingNew = false;
    void setProfile(value === '' ? null : value).then(() => {
      // A refused change leaves the stored value, and the select must show it again.
      if (profileSelect) profileSelect.value = device.layoutProfile ?? '';
    });
  }

  async function saveNewProfile(event: Event): Promise<void> {
    event.preventDefault();
    const name = newProfile.trim();
    if (!isValidProfile(name)) {
      newProfileInvalid = true;
      newProfileInput?.focus();
      return;
    }
    await setProfile(name);
    if (profileSelect) profileSelect.value = device.layoutProfile ?? '';
  }

  const idBase = $derived(`dev-${device.id}`);
</script>

<li class="device" data-state={status}>
  <div class="head">
    {#if mode === 'rename'}
      <form class="rename" onsubmit={saveRename}>
        <label for="{idBase}-name">{t('devices.rename.label', { name: device.name })}</label>
        <div class="rename-row">
          <input
            id="{idBase}-name"
            class="input"
            type="text"
            maxlength={NAME_MAX}
            autocomplete="off"
            aria-invalid={draftInvalid}
            aria-describedby="{idBase}-name-help"
            bind:this={renameInput}
            bind:value={draft}
            oninput={() => (draftInvalid = false)}
            onkeydown={onRenameKey}
          />
          <button type="submit" class="btn" disabled={busy}>{busy ? t('devices.busy') : t('devices.rename.save')}</button>
          <button type="button" class="btn" disabled={busy} onclick={() => leave('rename')}>{t('devices.rename.cancel')}</button>
        </div>
        <p id="{idBase}-name-help" class="small" class:problem={draftInvalid}>
          {draftInvalid ? t('devices.rename.invalid') : t('devices.rename.help')}
        </p>
      </form>
    {:else}
      <h3 class="name">{device.name}</h3>
    {/if}
    <p class="status" data-testid="device-status">
      <span class="dot" aria-hidden="true"></span>
      <span class="word">{stateWord}</span>
    </p>
  </div>

  <p class="meta">{details.join(' · ')}</p>
  <p class="meta">{seen}</p>

  {#if mode === 'revoke'}
    <div class="confirm" role="group" aria-labelledby="{idBase}-revoke-title">
      <p id="{idBase}-revoke-title" class="confirm-title">{t('devices.revoke.title', { name: device.name })}</p>
      <p class="muted">{t('devices.revoke.body')}</p>
      <div class="actions">
        <button type="button" class="btn" disabled={busy} bind:this={keepButton} onclick={() => leave('revoke')}>{t('devices.revoke.cancel')}</button>
        <button type="button" class="btn btn-danger" disabled={busy} onclick={revoke}>
          {busy ? t('devices.busy') : t('devices.revoke.confirm', { name: device.name })}
        </button>
      </div>
    </div>
  {:else}
    <div class="controls">
      <div class="profile">
        <label for="{idBase}-profile">{t('devices.profile.label')}</label>
        <select
          id="{idBase}-profile"
          class="input"
          disabled={busy}
          bind:this={profileSelect}
          value={device.layoutProfile ?? ''}
          onchange={onProfileChange}
        >
          <option value="">{t('devices.profile.default')}</option>
          {#each options as profile (profile)}
            <option value={profile}>{profile}</option>
          {/each}
          <option value={NEW}>{t('devices.profile.new')}</option>
        </select>
      </div>
      <div class="actions">
        <button type="button" class="btn" disabled={busy || mode === 'rename'} bind:this={renameButton} onclick={startRename}>
          {t('devices.rename')}
        </button>
        <button type="button" class="btn" disabled={busy} onclick={toggleBlock}>
          {device.blocked ? t('devices.unblock') : t('devices.block')}
        </button>
        <button type="button" class="btn btn-danger" disabled={busy} bind:this={revokeButton} onclick={askRevoke}>
          {t('devices.revoke')}
        </button>
      </div>
    </div>
    {#if choosingNew}
      <form class="new-profile" onsubmit={saveNewProfile}>
        <label for="{idBase}-newprofile">{t('devices.profile.newLabel')}</label>
        <div class="rename-row">
          <input
            id="{idBase}-newprofile"
            class="input mono"
            type="text"
            maxlength="64"
            autocomplete="off"
            spellcheck="false"
            aria-invalid={newProfileInvalid}
            aria-describedby="{idBase}-newprofile-help"
            bind:this={newProfileInput}
            bind:value={newProfile}
            oninput={() => (newProfileInvalid = false)}
          />
          <button type="submit" class="btn" disabled={busy}>{t('devices.profile.save')}</button>
        </div>
        <p id="{idBase}-newprofile-help" class="small" class:problem={newProfileInvalid}>
          {newProfileInvalid ? t('devices.profile.invalid') : t('devices.profile.help')}
        </p>
      </form>
    {/if}
    <p class="small muted">{t('devices.profile.note')}</p>
  {/if}

  {#if error !== ''}
    <p class="problem" role="alert">{error}</p>
  {/if}
</li>

<style>
  .device {
    display: grid;
    gap: var(--space-3);
    padding: var(--space-5) 0;
    border-top: 1px solid var(--border);
    list-style: none;
  }
  .head {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-start;
    justify-content: space-between;
    gap: var(--space-3) var(--space-5);
  }
  .name {
    font-size: 1rem;
    font-weight: 600;
    overflow-wrap: anywhere;
  }
  .status {
    display: inline-flex;
    align-items: center;
    gap: var(--space-3);
    font-weight: 500;
  }
  /* The dot marks the real state next to its word: filled for online, hollow for offline, square for blocked. */
  .dot {
    width: 10px;
    height: 10px;
    border-radius: 50%;
    border: 2px solid var(--text-muted);
    box-sizing: border-box;
  }
  [data-state='online'] .dot {
    background: var(--ok);
    border-color: var(--ok);
  }
  [data-state='blocked'] .dot {
    border-radius: 2px;
    background: var(--crit);
    border-color: var(--crit);
  }
  [data-state='blocked'] .word {
    color: var(--crit);
  }
  .meta {
    color: var(--text-muted);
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
  .controls {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-end;
    justify-content: space-between;
    gap: var(--space-4) var(--space-5);
  }
  .profile {
    display: grid;
    gap: var(--space-2);
  }
  label {
    font-size: 0.8125rem;
    font-weight: 500;
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-3);
  }
  .rename {
    display: grid;
    gap: var(--space-2);
    flex: 1 1 18rem;
  }
  .rename-row {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-3);
  }
  .rename-row .input {
    flex: 1 1 10rem;
    min-width: 0;
  }
  .new-profile {
    display: grid;
    gap: var(--space-2);
  }
  .confirm {
    display: grid;
    gap: var(--space-3);
    padding: var(--space-4);
    border: 1px solid var(--crit);
    border-radius: var(--radius-card);
  }
  .confirm-title {
    font-weight: 600;
  }
  .confirm .actions {
    justify-content: flex-end;
  }
</style>
