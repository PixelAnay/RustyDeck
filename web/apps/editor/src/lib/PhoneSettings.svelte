<script lang="ts">
  import { agent } from './agent.svelte';
  import { t, type MessageKey } from './i18n';
  import { minutesToTime, parseField, PhoneSettings, timeToMinutes, type PhoneKey, type PhoneValues } from './phone-settings.svelte';

  const model = new PhoneSettings(agent.api);
  void model.load();

  const values = $derived(model.values);

  // What the owner is typing for each number, and why it is not saved yet. A valid entry is saved at once.
  let drafts = $state<Record<string, string>>({});
  let errors = $state<Record<string, string>>({});

  function shown(key: PhoneKey, scale: number): string {
    if (drafts[key] !== undefined) return drafts[key];
    if (!values) return '';
    const n = (values[key] as number) / scale;
    return String(Math.ceil(n) === n ? n : Math.round(n * 10) / 10);
  }

  function typed(key: PhoneKey, raw: string, scale: number): void {
    if (!values) return;
    drafts[key] = raw;
    const r = parseField(key, raw, values, scale);
    if (r.ok) {
      delete errors[key];
      void model.set({ [key]: r.value } as Partial<PhoneValues>);
    } else {
      errors[key] = r.error;
    }
  }

  function settled(key: PhoneKey): void {
    if (!errors[key]) delete drafts[key];
  }

  function timeChanged(key: 'nightStartMin' | 'nightEndMin', raw: string): void {
    const m = timeToMinutes(raw);
    if (m === null) {
      errors[key] = t('ph.err.time');
      return;
    }
    delete errors[key];
    void model.set({ [key]: m } as Partial<PhoneValues>);
  }
</script>

{#snippet toggle(key: PhoneKey, label: MessageKey, help?: MessageKey)}
  {#if values}
    <div class="item">
      <label class="check">
        <input
          type="checkbox"
          checked={values[key] as boolean}
          aria-describedby={help ? `ph-${key}-help` : undefined}
          onchange={(e) => void model.set({ [key]: e.currentTarget.checked } as Partial<PhoneValues>)}
        />
        <span>{t(label)}</span>
      </label>
      {#if help}<p class="hint" id={`ph-${key}-help`}>{t(help)}</p>{/if}
    </div>
  {/if}
{/snippet}

{#snippet num(key: PhoneKey, label: MessageKey, help?: MessageKey, scale = 1, off = false)}
  <div class="item">
    <label class="field" for={`ph-${key}`}>
      <span>{t(label)}</span>
    </label>
    <input
      id={`ph-${key}`}
      class="input num"
      type="text"
      inputmode="decimal"
      autocomplete="off"
      disabled={off}
      value={shown(key, scale)}
      aria-invalid={errors[key] ? 'true' : undefined}
      aria-describedby={`${errors[key] ? `ph-${key}-err ` : ''}${help ? `ph-${key}-help` : ''}`.trim() || undefined}
      oninput={(e) => typed(key, e.currentTarget.value, scale)}
      onblur={() => settled(key)}
    />
    {#if errors[key]}<p class="msg-err" id={`ph-${key}-err`} role="alert">{errors[key]}</p>{/if}
    {#if help}<p class="hint" id={`ph-${key}-help`}>{t(help)}</p>{/if}
  </div>
{/snippet}

{#snippet clock(key: 'nightStartMin' | 'nightEndMin', label: MessageKey, off: boolean)}
  {#if values}
    <div class="item">
      <label class="field" for={`ph-${key}`}><span>{t(label)}</span></label>
      <input
        id={`ph-${key}`}
        class="input num"
        type="time"
        disabled={off}
        value={minutesToTime(values[key])}
        aria-invalid={errors[key] ? 'true' : undefined}
        aria-describedby={errors[key] ? `ph-${key}-err` : undefined}
        onchange={(e) => timeChanged(key, e.currentTarget.value)}
      />
      {#if errors[key]}<p class="msg-err" id={`ph-${key}-err`} role="alert">{errors[key]}</p>{/if}
    </div>
  {/if}
{/snippet}

<section class="stack" aria-labelledby="ph-title">
  <h2 id="ph-title">{t('ph.title')}</h2>
  <p class="hint">{t('ph.lead')}</p>

  {#if model.loadError}
    <p class="msg-err" role="alert">
      {t('auto.err.load', { reason: model.loadError })}
      {t('ph.loadNext')}
      <button type="button" class="btn" onclick={() => model.load()}>{t('save.retry')}</button>
    </p>
  {:else if !values}
    <p class="hint" role="status">{t('auto.loading')}</p>
  {:else}
    <div class="group" role="group" aria-labelledby="ph-dim">
      <h3 id="ph-dim">{t('ph.dim.title')}</h3>
      {@render num('idleDimSec', 'ph.dim.idle', 'ph.dim.idle.help', 60)}
      {@render num('dimLevel', 'ph.dim.level', 'ph.dim.level.help')}
    </div>

    <div class="group" role="group" aria-labelledby="ph-night">
      <h3 id="ph-night">{t('ph.night.title')}</h3>
      {@render toggle('scheduleOn', 'ph.night.schedule')}
      <div class="pair">
        {@render clock('nightStartMin', 'ph.night.start', !values.scheduleOn)}
        {@render clock('nightEndMin', 'ph.night.end', !values.scheduleOn)}
      </div>
      {@render toggle('lightNight', 'ph.night.light', 'ph.night.light.help')}
      <div class="pair">
        {@render num('lightOnLux', 'ph.night.lightOn', undefined, 1, !values.lightNight)}
        {@render num('lightOffLux', 'ph.night.lightOff', undefined, 1, !values.lightNight)}
      </div>
      {@render toggle('lockNight', 'ph.night.lock', 'ph.night.lock.help')}
      {@render toggle('blackAtNight', 'ph.night.black')}
      {@render num('nightLevel', 'ph.night.level', 'ph.night.level.help')}
    </div>

    <div class="group" role="group" aria-labelledby="ph-screen">
      <h3 id="ph-screen">{t('ph.screen.title')}</h3>
      {@render toggle('burnIn', 'ph.screen.burn', 'ph.screen.burn.help')}
      <div class="pair">
        {@render num('burnInMinutes', 'ph.screen.burnMin', undefined, 1, !values.burnIn)}
        {@render num('burnInPx', 'ph.screen.burnPx', undefined, 1, !values.burnIn)}
      </div>
      {@render toggle('aod', 'ph.screen.aod', 'ph.screen.aod.help')}
    </div>

    <div class="group" role="group" aria-labelledby="ph-standby">
      <h3 id="ph-standby">{t('ph.standby.title')}</h3>
      {@render toggle('standby', 'ph.standby.on', 'ph.standby.on.help')}
      {@render num('standbyAfterSec', 'ph.standby.after', undefined, 1, !values.standby)}
    </div>

    <div class="group" role="group" aria-labelledby="ph-battery">
      <h3 id="ph-battery">{t('ph.battery.title')}</h3>
      {@render toggle('batteryReminder', 'ph.battery.on', 'ph.battery.on.help')}
      <div class="pair">
        {@render num('batteryHoldMin', 'ph.battery.hold', undefined, 1, !values.batteryReminder)}
        {@render num('batteryRepeatHours', 'ph.battery.repeat', undefined, 1, !values.batteryReminder)}
      </div>
    </div>

    <div class="group" role="group" aria-labelledby="ph-kiosk">
      <h3 id="ph-kiosk">{t('ph.kiosk.title')}</h3>
      {@render toggle('startOnBoot', 'ph.kiosk.boot', 'ph.kiosk.boot.help')}
      {@render toggle('homeApp', 'ph.kiosk.home', 'ph.kiosk.home.help')}
      {@render toggle('pinned', 'ph.kiosk.pin', 'ph.kiosk.pin.help')}
    </div>

    {#if model.status === 'error'}
      <p class="msg-err" role="alert">
        {model.errorText}
        <button type="button" class="btn" onclick={() => model.retry()}>{t('save.retry')}</button>
      </p>
    {:else}
      <p class="hint" role="status">
        {model.status === 'saved' ? t('save.saved') : model.status === 'pending' ? t('save.pending') : t('save.saving')}
      </p>
    {/if}
  {/if}
</section>

<style>
  section {
    padding-top: var(--space-6);
    border-top: var(--line);
  }
  h2 {
    margin: 0;
    font-size: 1rem;
  }
  h3 {
    margin: 0;
    font-size: 0.9375rem;
    font-weight: 600;
  }
  .group {
    display: grid;
    gap: var(--space-4);
    padding-top: var(--space-5);
    border-top: var(--line-soft);
    max-width: 40rem;
  }
  .pair {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-5);
  }
  .item {
    display: grid;
    gap: var(--space-2);
    align-content: start;
  }
  .item p {
    margin: 0;
  }
  .num {
    width: 9rem;
    max-width: 100%;
  }
  .input[aria-invalid='true'] {
    border-color: var(--crit);
  }
  .check {
    display: inline-flex;
    align-items: center;
    gap: var(--space-3);
    min-height: 44px;
    cursor: pointer;
  }
  .check input {
    width: 20px;
    height: 20px;
    margin: 0;
    accent-color: var(--accent);
    border-radius: 0;
  }
  .check:has(input:focus-visible) {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
</style>
