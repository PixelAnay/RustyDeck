<script lang="ts">
  import { agent } from '../agent.svelte';
  import { RevisionConflictError, type Versioned } from '../api';
  import { loadActions, saveActions, testShortcut } from '../automation-api';
  import { reasonOf } from '../devices/errors';
  import { t } from '../i18n';
  import StepList from './StepList.svelte';
  import { CAPS_TOPIC, badgeFor, capName, explainText, parseCaps, shortcutNeeds, type Capability } from '../capabilities';
  import {
    KIND_HELP,
    KIND_LABEL,
    MAX_CYCLE,
    MAX_STEPS,
    SHORTCUT_KINDS,
    TEST_ERROR_KEY,
    delayMs,
    describeShortcut,
    newShortcut,
    uniqueShortcutId,
    validateShortcut,
    type ActionsFile,
    type Shortcut,
    type ShortcutKind
  } from '../shortcuts';

  let file = $state<Versioned<ActionsFile> | null>(null);
  let loadError = $state('');
  let draft = $state<Shortcut | null>(null);
  let isNew = $state(false);
  let saving = $state(false);
  let saveError = $state('');
  let showProblems = $state(false);
  let testing = $state<string | null>(null);
  let testNote = $state<{ id: string; ok: boolean; text: string } | null>(null);
  let testValue = $state<Record<string, number>>({});
  let newKind = $state<ShortcutKind>('keys');

  let caps = $state<Capability[] | null>(null);
  // What this computer can do arrives on the caps topic. Nothing is polled.
  $effect(() => {
    if (agent.status !== 'ready') return;
    return agent.hub.watch(CAPS_TOPIC, (view) => {
      caps = parseCaps(view.data);
    });
  });
  const capOf = (id: string): Capability | null => caps?.find((c) => c.id === id) ?? null;
  const missing = (sc: Shortcut): Capability[] => shortcutNeeds(sc).flatMap((id) => { const c = capOf(id); return c && !c.available ? [c] : []; });

  const shortcuts = $derived(file?.data.shortcuts ?? []);
  const foreign = $derived(file?.data.foreign ?? []);
  const problems = $derived(draft ? validateShortcut(draft) : []);
  const hasError = (field: string): boolean => showProblems && problems.some((p) => p.field === field);

  async function load(): Promise<void> {
    loadError = '';
    try {
      file = await loadActions(agent.api);
    } catch (error) {
      loadError = reasonOf(error);
    }
  }
  void load();

  const takenIds = (): { id: string }[] => [...shortcuts, ...foreign];

  function begin(kind: ShortcutKind): void {
    draft = newShortcut(kind, takenIds());
    isNew = true;
    showProblems = false;
    saveError = '';
  }

  function edit(sc: Shortcut): void {
    draft = structuredClone($state.snapshot(sc));
    isNew = false;
    showProblems = false;
    saveError = '';
  }

  async function write(next: Shortcut[]): Promise<boolean> {
    if (!file) return false;
    saving = true;
    saveError = '';
    try {
      file = await saveActions(agent.api, { ...file.data, shortcuts: next }, file.revision);
      return true;
    } catch (error) {
      saveError = error instanceof RevisionConflictError ? t('api.conflict') : t('auto.err.save', { reason: reasonOf(error) });
      if (error instanceof RevisionConflictError) void load();
      return false;
    } finally {
      saving = false;
    }
  }

  async function save(): Promise<void> {
    if (!draft) return;
    showProblems = true;
    if (problems.length > 0) return;
    const clean: Shortcut = { ...$state.snapshot(draft), label: draft.label.trim() };
    if (isNew) clean.id = uniqueShortcutId(clean.label, takenIds());
    const next = isNew ? [...shortcuts, clean] : shortcuts.map((s) => (s.id === clean.id ? clean : s));
    if (await write(next)) draft = null;
  }

  async function remove(sc: Shortcut): Promise<void> {
    await write(shortcuts.filter((s) => s.id !== sc.id));
  }

  async function test(sc: Shortcut): Promise<void> {
    testing = sc.id;
    testNote = null;
    try {
      const value = sc.kind === 'number' ? (testValue[sc.id] ?? sc.number.min) : undefined;
      const result = await testShortcut(agent.hub, sc.id, value);
      if (result.ok) testNote = { id: sc.id, ok: true, text: t('sc.test.ok') };
      else testNote = { id: sc.id, ok: false, text: t(TEST_ERROR_KEY[result.code] ?? 'sc.test.failed') + (result.message ? ` ${result.message}` : '') };
    } catch (error) {
      testNote = { id: sc.id, ok: false, text: t('sc.test.unreachable', { reason: reasonOf(error) }) };
    } finally {
      testing = null;
    }
  }
</script>

<div class="stack">
  <p class="hint">{t('sc.lead')}</p>

  {#if loadError}
    <p class="msg-err" role="alert">{t('auto.err.load', { reason: loadError })} <button type="button" class="btn" onclick={load}>{t('save.retry')}</button></p>
  {:else if !file}
    <p class="hint" role="status">{t('auto.loading')}</p>
  {:else}
    {#if shortcuts.length === 0 && !draft}
      <p class="hint">{t('sc.empty')}</p>
    {:else if shortcuts.length > 0}
      <ul class="items" aria-label={t('sc.list')}>
        {#each shortcuts as sc (sc.id)}
          <li>
            <div class="main">
              <strong>{sc.label || sc.id}</strong>
              <span class="hint">{t(KIND_LABEL[sc.kind])}: {describeShortcut(sc)}</span>
              {#each missing(sc) as cap (cap.id)}
                <span class="msg-err" role="note"><span class="badge muted">{t(badgeFor(cap).label)}</span> {capName(cap.id)}. {explainText(cap)}</span>
              {/each}
              {#if testNote && testNote.id === sc.id}
                <span class={testNote.ok ? 'msg-ok' : 'msg-err'} role="status">{testNote.text}</span>
              {/if}
            </div>
            <div class="row">
              {#if sc.kind === 'number'}
                <label class="visually-hidden" for={`tv-${sc.id}`}>{t('sc.test.value')}</label>
                <input
                  id={`tv-${sc.id}`}
                  class="input narrow"
                  type="number"
                  min={sc.number.min}
                  max={sc.number.max}
                  step={sc.number.step}
                  value={testValue[sc.id] ?? sc.number.min}
                  oninput={(e) => (testValue[sc.id] = Number(e.currentTarget.value))}
                />
              {/if}
              <button type="button" class="btn" disabled={testing !== null} onclick={() => test(sc)}>
                {testing === sc.id ? t('sc.test.running') : t('sc.test')}
              </button>
              <button type="button" class="btn" onclick={() => edit(sc)}>{t('auto.edit')}</button>
              <button type="button" class="btn btn-danger" disabled={saving} onclick={() => remove(sc)}>{t('auto.delete')}</button>
            </div>
          </li>
        {/each}
      </ul>
    {/if}
    {#if foreign.length > 0}
      <p class="hint">{t('sc.foreign', { count: foreign.length })}</p>
    {/if}

    {#if !draft}
      <div class="row">
        <label class="field inline">
          <span>{t('sc.newKind')}</span>
          <select class="input" bind:value={newKind}>
            {#each SHORTCUT_KINDS as kind (kind)}
              <option value={kind}>{t(KIND_LABEL[kind])}</option>
            {/each}
          </select>
        </label>
        <button type="button" class="btn btn-primary" onclick={() => begin(newKind)}>{t('sc.new')}</button>
      </div>
      {#if saveError}<p class="msg-err" role="alert">{saveError}</p>{/if}
    {:else}
      <form class="formbox" onsubmit={(e) => { e.preventDefault(); void save(); }} aria-label={t(isNew ? 'sc.form.new' : 'sc.form.edit')}>
        <h3>{t(KIND_LABEL[draft.kind])}</h3>
        <p class="hint">{t(KIND_HELP[draft.kind])}</p>

        <label class="field">
          <span>{t('sc.f.label')}</span>
          <input class="input" type="text" bind:value={draft.label} maxlength="40" aria-invalid={hasError('label')} />
        </label>

        <label class="field">
          <span>{t('sc.f.risk')}</span>
          <select class="input" bind:value={draft.risk}>
            {#if draft.risk === 'safe'}<option value="safe">{t('sc.risk.safe')}</option>{/if}
            <option value="confirm">{t('sc.risk.confirm')}</option>
            <option value="dangerous">{t('sc.risk.dangerous')}</option>
          </select>
        </label>

        {#if shortcutNeeds(draft).length > 0}
          <div class="field">
            <span>{t('sc.cap.needs')}</span>
            <ul class="items" aria-label={t('sc.cap.needs')}>
              {#each shortcutNeeds(draft) as id (id)}
                {@const cap = capOf(id)}
                <li>
                  <div class="main">
                    <strong>{capName(id)}</strong>
                    {#if cap}<span class="hint">{explainText(cap)}</span>{/if}
                  </div>
                  {#if cap}<span class="badge {badgeFor(cap).tone}">{t(badgeFor(cap).label)}</span>{/if}
                </li>
              {/each}
            </ul>
          </div>
        {/if}

        {#if draft.kind === 'launch'}
          <label class="field">
            <span>{t('sc.f.program')}</span>
            <input class="input mono" type="text" bind:value={draft.value} placeholder={'C:\\Windows\\System32\\notepad.exe'} aria-invalid={hasError('value')} />
            <span class="hint">{t('sc.f.program.help')}</span>
          </label>
          <label class="field">
            <span>{t('sc.f.args')}</span>
            <textarea class="input" bind:value={draft.args} aria-invalid={hasError('args')}></textarea>
            <span class="hint">{t('sc.f.args.help')}</span>
          </label>
          <label class="field">
            <span>{t('sc.f.cwd')}</span>
            <input class="input mono" type="text" bind:value={draft.cwd} aria-invalid={hasError('cwd')} />
          </label>
        {:else if draft.kind === 'keys'}
          <label class="field">
            <span>{t('sc.f.chord')}</span>
            <input class="input mono" type="text" bind:value={draft.value} placeholder="Ctrl+Shift+M" aria-invalid={hasError('value')} />
            <span class="hint">{t('sc.f.chord.help')}</span>
          </label>
        {:else if draft.kind === 'text'}
          <label class="field">
            <span>{t('sc.f.text')}</span>
            <textarea class="input" bind:value={draft.value} aria-invalid={hasError('value')}></textarea>
            <span class="hint">{t('sc.f.text.help')}</span>
          </label>
        {:else if draft.kind === 'macro'}
          <StepList bind:steps={draft.steps} max={MAX_STEPS} legend="sc.f.steps" help={t('sc.f.steps.help', { max: MAX_STEPS, ms: delayMs(draft.steps) })} invalid={hasError('steps')} />
        {:else if draft.kind === 'cycle'}
          <StepList bind:steps={draft.steps} max={MAX_CYCLE} legend="sc.f.cycle" help={t('sc.f.cycle.help', { max: MAX_CYCLE })} invalid={hasError('steps')} />
        {:else if draft.kind === 'toggle'}
          <StepList bind:steps={draft.on} max={MAX_STEPS} legend="sc.f.on" invalid={hasError('on')} />
          <StepList bind:steps={draft.off} max={MAX_STEPS} legend="sc.f.off" invalid={hasError('off')} />
          <label class="check">
            <input type="checkbox" bind:checked={draft.initial} />
            <span>{t('sc.f.initial')}</span>
          </label>
        {:else if draft.kind === 'number'}
          <div class="row">
            <label class="field"><span>{t('sc.f.min')}</span><input class="input narrow" type="number" bind:value={draft.number.min} aria-invalid={hasError('number')} /></label>
            <label class="field"><span>{t('sc.f.max')}</span><input class="input narrow" type="number" bind:value={draft.number.max} aria-invalid={hasError('number')} /></label>
            <label class="field"><span>{t('sc.f.step')}</span><input class="input narrow" type="number" bind:value={draft.number.step} aria-invalid={hasError('number')} /></label>
          </div>
          <StepList bind:steps={draft.steps} max={MAX_STEPS} legend="sc.f.numberSteps" help={t('sc.f.numberSteps.help')} invalid={hasError('steps')} />
        {/if}

        {#if showProblems && problems.length > 0}
          <ul class="problems msg-err" role="alert">
            {#each problems as p, i (i)}<li>{t(p.message)}</li>{/each}
          </ul>
        {/if}
        {#if saveError}<p class="msg-err" role="alert">{saveError}</p>{/if}

        <div class="row">
          <button type="submit" class="btn btn-primary" disabled={saving}>{saving ? t('save.saving') : t('auto.save')}</button>
          <button type="button" class="btn" onclick={() => (draft = null)}>{t('auto.cancel')}</button>
        </div>
        {#if !isNew}<p class="hint">{t('sc.test.saved')}</p>{/if}
      </form>
    {/if}
  {/if}
</div>

<style>
  .formbox {
    display: grid;
    gap: var(--space-5);
    padding-top: var(--space-5);
    border-top: var(--line-soft);
  }
  h3 {
    margin: 0;
    font-size: 1rem;
  }
  .narrow {
    width: 7rem;
  }
  .inline {
    grid-auto-flow: column;
    align-items: center;
    gap: var(--space-3);
  }
  .check {
    display: inline-flex;
    align-items: center;
    gap: var(--space-3);
    min-height: 44px;
  }
  .problems {
    margin: 0;
    padding-inline-start: var(--space-5);
  }
</style>
