<script lang="ts">
  import { agent } from '../agent.svelte';
  import { RevisionConflictError, type Versioned } from '../api';
  import { loadActions, loadRules, pauseRules, saveRules, testRule } from '../automation-api';
  import { reasonOf } from '../devices/errors';
  import { t } from '../i18n';
  import {
    COMPARE_OPS,
    fieldValue,
    writeField,
    MAX_ACTIONS,
    MAX_CONDITIONS,
    actionSpecs,
    conditions as conditionSpecs,
    examples,
    isPaused,
    newAction,
    newCondition,
    newRule,
    parseRulesState,
    pauseMinutesLeft,
    ruleFromExample,
    sentence,
    specOf,
    validateRule,
    type ActionType,
    type Condition,
    type Rule,
    type RuleExample,
    type RulesFile,
    type RulesState,
    type RuleTestResult
  } from '../rules';

  let file = $state<Versioned<RulesFile> | null>(null);
  let pages = $state<{ id: string; title: string }[]>([]);
  let shortcuts = $state<{ id: string; label: string }[]>([]);
  let loadError = $state('');
  let draft = $state<Rule | null>(null);
  let isNew = $state(false);
  let saving = $state(false);
  let saveError = $state('');
  let showProblems = $state(false);
  let testing = $state<string | null>(null);
  let tested = $state<{ id: string; result: RuleTestResult | null; error: string } | null>(null);
  let now = $state(Date.now());
  let pauseBusy = $state(false);
  let live = $state<RulesState | null>(null);

  const rules = $derived(file?.data.rules ?? []);
  const problems = $derived(draft ? validateRule(draft) : []);
  const paused = $derived(live ? isPaused(live, now) : false);
  const statusOf = (id: string) => live?.statuses.find((s) => s.id === id);

  // The agent publishes pause state and which rules are active. Nothing here is polled.
  $effect(() => {
    return agent.hub.watch('rules.state', (view) => {
      live = parseRulesState(view.data);
      now = Date.now();
    });
  });

  const pageTitle = (id: string): string => pages.find((p) => p.id === id)?.title ?? id;
  const shortcutLabel = (id: string): string => shortcuts.find((s) => s.id === id)?.label ?? id;
  const say = (rule: Rule): string => sentence(rule, pageTitle, shortcutLabel);

  async function load(): Promise<void> {
    loadError = '';
    try {
      file = await loadRules(agent.api);
    } catch (error) {
      loadError = reasonOf(error);
      return;
    }
    // Page names and shortcut names make the sentences readable. Missing ones fall back to ids.
    try {
      const layout = await agent.api.getConfig<{ pages?: { id: string; title: string }[] }>('layouts/default');
      pages = (layout.data.pages ?? []).filter((p) => typeof p.id === 'string').map((p) => ({ id: p.id, title: String(p.title ?? p.id) }));
    } catch {
      pages = [];
    }
    try {
      shortcuts = (await loadActions(agent.api)).data.shortcuts.map((s) => ({ id: s.id, label: s.label }));
    } catch {
      shortcuts = [];
    }
  }
  void load();

  function begin(rule: Rule): void {
    draft = rule;
    isNew = true;
    showProblems = false;
    saveError = '';
  }
  function edit(rule: Rule): void {
    draft = structuredClone($state.snapshot(rule));
    isNew = false;
    showProblems = false;
    saveError = '';
  }
  function useExample(ex: RuleExample): void {
    begin(ruleFromExample(ex, rules));
  }

  async function write(next: Rule[]): Promise<boolean> {
    if (!file) return false;
    saving = true;
    saveError = '';
    try {
      file = await saveRules(agent.api, { ...file.data, rules: next }, file.revision);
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
    const clean = { ...$state.snapshot(draft), name: draft.name.trim() };
    const next = isNew ? [...rules, clean] : rules.map((r) => (r.id === clean.id ? clean : r));
    if (await write(next)) draft = null;
  }

  async function setEnabled(rule: Rule, enabled: boolean): Promise<void> {
    await write(rules.map((r) => (r.id === rule.id ? { ...r, enabled } : r)));
  }

  async function remove(rule: Rule): Promise<void> {
    await write(rules.filter((r) => r.id !== rule.id));
  }

  async function test(rule: Rule): Promise<void> {
    testing = rule.id;
    tested = null;
    try {
      tested = { id: rule.id, result: await testRule(agent.api, rule.id), error: '' };
    } catch (error) {
      tested = { id: rule.id, result: null, error: t('rules.test.failed', { reason: reasonOf(error) }) };
    } finally {
      testing = null;
    }
  }

  async function pause(minutes: number): Promise<void> {
    pauseBusy = true;
    saveError = '';
    try {
      await pauseRules(agent.api, minutes);
    } catch (error) {
      saveError = t('auto.err.save', { reason: reasonOf(error) });
    } finally {
      pauseBusy = false;
    }
  }
  function setType(i: number, type: string): void {
    if (draft) draft.when[i] = newCondition(type);
  }
  function setActionType(i: number, type: ActionType): void {
    if (draft) draft.then[i] = newAction(type);
  }

  function describeResult(rule: Rule, r: RuleTestResult): string {
    return r.wouldFire ? t('rules.test.fires') : t('rules.test.waits');
  }
  const hasError = (field: string): boolean => showProblems && problems.some((p) => p.field === field);
</script>

<div class="stack">
  <p class="hint">{t('rules.lead')}</p>

  {#if loadError}
    <p class="msg-err" role="alert">{t('auto.err.load', { reason: loadError })} <button type="button" class="btn" onclick={load}>{t('save.retry')}</button></p>
  {:else if !file}
    <p class="hint" role="status">{t('auto.loading')}</p>
  {:else}
    <div class="pause" role="group" aria-label={t('rules.pause.title')}>
      <div class="row">
        <strong>{paused && live ? t('rules.pause.on', { min: pauseMinutesLeft(live, now) }) : t('rules.pause.off')}</strong>
        {#if paused}
          <button type="button" class="btn" disabled={pauseBusy} onclick={() => pause(0)}>{t('rules.pause.resume')}</button>
        {:else}
          <button type="button" class="btn" disabled={pauseBusy || rules.length === 0} onclick={() => pause(60)}>{t('rules.pause.hour')}</button>
        {/if}
      </div>
      <p class="hint">{t('rules.pause.help')}</p>
    </div>

    {#if live && live.errors.length > 0}
      <ul class="msg-err" role="alert" aria-label={t('rules.errors')}>
        {#each live.errors as e, i (i)}<li>{e}</li>{/each}
      </ul>
    {/if}

    {#if rules.length === 0 && !draft}
      <p class="hint">{t('rules.empty')}</p>
    {:else if rules.length > 0}
      <ul class="items" aria-label={t('rules.list')}>
        {#each rules as rule (rule.id)}
          <li>
            <div class="main">
              {#if rule.name}<strong>{rule.name}</strong>{/if}
              <span class:muted={!rule.enabled}>{say(rule) || t('rules.incomplete')}</span>
              {#if statusOf(rule.id)?.active}<span class="badge ok">{t('rules.status.active')}</span>{:else if statusOf(rule.id)?.pending}<span class="badge warn">{t('rules.status.pending')}</span>{/if}
              {#if tested && tested.id === rule.id}
                {#if tested.result}
                  <span role="status" class={tested.result.wouldFire ? 'msg-ok' : 'hint'}>
                    {describeResult(rule, tested.result)}
                    {#each tested.result.conditions as met, i (i)}
                      <span class="badge {met === true ? 'ok' : met === false ? 'muted' : 'warn'}">{t(met === true ? 'rules.test.met' : met === false ? 'rules.test.notMet' : 'rules.test.unknown', { n: i + 1 })}</span>
                    {/each}
                  </span>
                {:else}
                  <span class="msg-err" role="status">{tested.error}</span>
                {/if}
              {/if}
            </div>
            <div class="row">
              <label class="check">
                <input type="checkbox" checked={rule.enabled} disabled={saving} onchange={(e) => setEnabled(rule, e.currentTarget.checked)} />
                <span>{t('rules.enabled')}</span>
              </label>
              <button type="button" class="btn" disabled={testing !== null} onclick={() => test(rule)}>{testing === rule.id ? t('rules.test.running') : t('rules.test')}</button>
              <button type="button" class="btn" onclick={() => edit(rule)}>{t('auto.edit')}</button>
              <button type="button" class="btn btn-danger" disabled={saving} onclick={() => remove(rule)}>{t('auto.delete')}</button>
            </div>
          </li>
        {/each}
      </ul>
    {/if}

    {#if !draft}
      <div class="row">
        <button type="button" class="btn btn-primary" onclick={() => begin(newRule(rules))}>{t('rules.new')}</button>
      </div>
      {#if saveError}<p class="msg-err" role="alert">{saveError}</p>{/if}

      <section class="stack" aria-labelledby="rules-examples">
        <h3 id="rules-examples">{t('rules.examples')}</h3>
        <ul class="items">
          {#each examples as ex (ex.id)}
            <li>
              <div class="main">
                <strong>{t(ex.title)}</strong>
                <span class="hint">{say({ ...ex.rule, id: ex.id })}</span>
              </div>
              <button type="button" class="btn" onclick={() => useExample(ex)}>{t('rules.useExample')}</button>
            </li>
          {/each}
        </ul>
      </section>
    {:else}
      <form class="formbox" onsubmit={(e) => { e.preventDefault(); void save(); }} aria-label={t(isNew ? 'rules.form.new' : 'rules.form.edit')}>
        <p class="preview" role="status" aria-live="polite">{say(draft) || t('rules.incomplete')}</p>

        <label class="field">
          <span>{t('rules.f.name')}</span>
          <input class="input" type="text" bind:value={draft.name} maxlength="60" />
        </label>

        <fieldset>
          <legend>{t('rules.f.when')}</legend>
          {#if draft.when.length > 1}
            <label class="field inline">
              <span>{t('rules.f.mode')}</span>
              <select class="input" bind:value={draft.mode}>
                <option value="all">{t('rules.f.modeAll')}</option>
                <option value="any">{t('rules.f.modeAny')}</option>
              </select>
            </label>
          {/if}
          {#each draft.when as cond, i (i)}
            <div class="row cond">
              <select class="input" aria-label={t('rules.f.condition', { n: i + 1 })} value={cond.type} onchange={(e) => setType(i, e.currentTarget.value)}>
                {#if !specOf(cond.type)}<option value={cond.type}>{cond.type}</option>{/if}
                {#each conditionSpecs as spec (spec.type)}<option value={spec.type}>{t(spec.label)}</option>{/each}
              </select>
              {#each specOf(cond.type)?.fields ?? [] as f (f.key)}
                {#if f.kind === 'compare'}
                  <select class="input" aria-label={t(f.label)} value={fieldValue(cond, f.key)} onchange={(e) => writeField(cond, f.key, e.currentTarget.value, false)}>
                    {#each COMPARE_OPS as op (op.value)}<option value={op.value}>{t(op.label)}</option>{/each}
                  </select>
                {:else}
                  <input
                    class="input"
                    class:narrow={f.kind === 'number' || f.kind === 'time'}
                    type={f.kind === 'number' ? 'number' : f.kind === 'time' ? 'time' : 'text'}
                    aria-label={t(f.label)}
                    placeholder={f.kind === 'text' ? t(f.label) : undefined}
                    min={f.min}
                    max={f.max}
                    value={fieldValue(cond, f.key)}
                    oninput={(e) => writeField(cond, f.key, e.currentTarget.value, f.kind === 'number')}
                  />
                {/if}
              {/each}
              <button type="button" class="btn btn-danger" aria-label={t('rules.f.removeCondition', { n: i + 1 })} disabled={draft.when.length === 1} onclick={() => draft && (draft.when = draft.when.filter((_, n) => n !== i))}>{t('auto.remove')}</button>
            </div>
          {/each}
          <button type="button" class="btn" disabled={draft.when.length >= MAX_CONDITIONS} onclick={() => draft && draft.when.push(newCondition('cpu_above'))}>{t('rules.f.addCondition')}</button>
        </fieldset>

        <label class="field">
          <span>{t('rules.f.for')}</span>
          <input class="input narrow" type="number" min="0" max="3600" bind:value={draft.forSecs} aria-invalid={hasError('for')} />
          <span class="hint">{t('rules.f.for.help')}</span>
        </label>

        <fieldset>
          <legend>{t('rules.f.then')}</legend>
          {#each draft.then as action, i (i)}
            <div class="row cond">
              <select class="input" aria-label={t('rules.f.action', { n: i + 1 })} value={action.type} onchange={(e) => setActionType(i, e.currentTarget.value as ActionType)}>
                {#each actionSpecs as spec (spec.type)}<option value={spec.type}>{t(spec.label)}</option>{/each}
              </select>
              {#if action.type === 'goto_page'}
                <select class="input" aria-label={t('rules.f.page')} bind:value={action.text}>
                  <option value="">{t('sc.f.choose')}</option>
                  {#each pages as p (p.id)}<option value={p.id}>{p.title}</option>{/each}
                </select>
                <input class="input narrow" type="number" min="0" max="60" aria-label={t('rules.f.countdown')} bind:value={action.seconds} />
              {:else if action.type === 'run_shortcut'}
                <select class="input" aria-label={t('rules.f.shortcut')} bind:value={action.text}>
                  <option value="">{t('sc.f.choose')}</option>
                  {#each shortcuts as s (s.id)}<option value={s.id}>{s.label}</option>{/each}
                </select>
              {:else if action.type === 'notify'}
                <input class="input" type="text" aria-label={t('rules.f.message')} placeholder={t('rules.f.message')} bind:value={action.text} />
              {:else if action.type === 'set_push'}
                <input class="input" type="text" aria-label={t('rules.f.key')} placeholder={t('rules.f.key')} bind:value={action.text} />
                <input class="input" type="text" aria-label={t('rules.f.pushValue')} placeholder={t('rules.f.pushValue')} bind:value={action.value} />
              {:else}
                <select class="input" aria-label={t('rules.f.night')} value={action.on === false ? 'off' : 'on'} onchange={(e) => (action.on = e.currentTarget.value === 'on')}>
                  <option value="on">{t('rules.f.nightOn')}</option>
                  <option value="off">{t('rules.f.nightOff')}</option>
                </select>
              {/if}
              <button type="button" class="btn btn-danger" aria-label={t('rules.f.removeAction', { n: i + 1 })} disabled={draft.then.length === 1} onclick={() => draft && (draft.then = draft.then.filter((_, n) => n !== i))}>{t('auto.remove')}</button>
            </div>
          {/each}
          <button type="button" class="btn" disabled={draft.then.length >= MAX_ACTIONS} onclick={() => draft && draft.then.push(newAction('notify'))}>{t('rules.f.addAction')}</button>
        </fieldset>

        <label class="check">
          <input type="checkbox" bind:checked={draft.whileActive} />
          <span>{t('rules.f.whileActive')}</span>
        </label>
        <label class="field">
          <span>{t('rules.f.cooldown')}</span>
          <input class="input narrow" type="number" min="0" max="86400" bind:value={draft.cooldownSecs} aria-invalid={hasError('cooldown')} />
          <span class="hint">{t('rules.f.cooldown.help')}</span>
        </label>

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
  .pause {
    display: grid;
    gap: var(--space-2);
    padding-bottom: var(--space-4);
    border-bottom: var(--line-soft);
  }
  h3 {
    margin: 0;
    font-size: 1rem;
  }
  .muted {
    color: var(--text-muted);
    text-decoration: line-through;
  }
  .preview {
    padding: var(--space-4);
    background: var(--bg);
    border-inline-start: var(--line);
    font-weight: 500;
  }
  .narrow {
    width: 8rem;
  }
  .inline {
    grid-auto-flow: column;
    align-items: center;
    gap: var(--space-3);
  }
  fieldset {
    margin: 0;
    padding: 0;
    border: 0;
    display: grid;
    gap: var(--space-3);
    justify-items: start;
  }
  legend {
    padding: 0;
    margin-bottom: var(--space-2);
    font-weight: 500;
  }
  .cond .input:not(.narrow) {
    flex: 1 1 10rem;
    min-width: 0;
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
