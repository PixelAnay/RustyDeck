<script lang="ts">
  import type { FieldModel } from '../options';
  import { t } from '../i18n';

  let {
    field,
    error = '',
    prefix,
    onchange,
    onreset
  }: {
    field: FieldModel;
    error?: string;
    prefix: string;
    onchange: (value: string | boolean) => void;
    onreset: () => void;
  } = $props();

  const s = $derived(field.schema);
  const id = $derived(`${prefix}-${s.key}`);
  const helpId = $derived(`${id}-help`);
  const errId = $derived(`${id}-err`);
  const describedBy = $derived([s.help ? helpId : '', error ? errId : ''].filter(Boolean).join(' ') || undefined);
</script>

<div class="field" class:invalid={error !== ''}>
  {#if s.type === 'toggle'}
    <div class="toggle-row">
      <label for={id}>{t(s.label)}</label>
      <input
        {id}
        type="checkbox"
        role="switch"
        checked={field.value === true}
        aria-describedby={describedBy}
        onchange={(e) => onchange(e.currentTarget.checked)}
      />
    </div>
  {:else if s.type === 'segmented'}
    <fieldset aria-describedby={describedBy}>
      <legend>{t(s.label)}</legend>
      <div class="segments">
        {#each field.choices as c (c.value)}
          <label class="seg" class:on={field.value === c.value}>
            <input type="radio" name={id} value={c.value} checked={field.value === c.value} onchange={() => onchange(c.value)} />
            <span>{c.label}</span>
          </label>
        {/each}
      </div>
    </fieldset>
  {:else}
    <label for={id}>{t(s.label)}</label>
    {#if s.type === 'select'}
      <select {id} value={String(field.value)} aria-describedby={describedBy} onchange={(e) => onchange(e.currentTarget.value)}>
        {#each field.choices as c (c.value)}<option value={c.value}>{c.label}</option>{/each}
      </select>
    {:else if s.type === 'textarea'}
      <textarea
        {id}
        rows="4"
        value={String(field.value)}
        placeholder={s.placeholder ? t(s.placeholder) : undefined}
        aria-describedby={describedBy}
        aria-invalid={error !== ''}
        oninput={(e) => onchange(e.currentTarget.value)}
      ></textarea>
    {:else if s.type === 'number'}
      <div class="with-unit">
        <input
          {id}
          type="number"
          inputmode="decimal"
          min={s.min}
          max={s.max}
          step={s.step ?? 'any'}
          value={field.set ? String(field.value) : ''}
          aria-describedby={describedBy}
          aria-invalid={error !== ''}
          oninput={(e) => onchange(e.currentTarget.value)}
        />
        {#if s.unit}<span class="unit">{s.unit}</span>{/if}
      </div>
    {:else}
      <input
        {id}
        type="text"
        value={String(field.value)}
        placeholder={s.placeholder ? t(s.placeholder) : undefined}
        aria-describedby={describedBy}
        aria-invalid={error !== ''}
        oninput={(e) => onchange(e.currentTarget.value)}
      />
    {/if}
  {/if}

  {#if s.help}<p id={helpId} class="help">{t(s.help)}</p>{/if}
  {#if error}<p id={errId} class="err" role="alert">{error}</p>{/if}
  {#if field.set}
    <button type="button" class="reset" onclick={onreset}>{t('inspector.reset', { name: t(s.label) })}</button>
  {/if}
</div>

<style>
  .field {
    display: grid;
    gap: var(--space-2);
  }
  label,
  legend {
    font-size: 0.8125rem;
    font-weight: 500;
  }
  fieldset {
    margin: 0;
    padding: 0;
    border: 0;
    min-width: 0;
  }
  legend {
    padding: 0;
    margin-bottom: var(--space-2);
  }
  input[type='text'],
  input[type='number'],
  select,
  textarea {
    width: 100%;
    min-height: 44px;
    padding: var(--space-3) var(--space-4);
    font: inherit;
    color: var(--text);
    background: var(--surface);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-control);
  }
  textarea {
    resize: vertical;
  }
  input::placeholder,
  textarea::placeholder {
    color: var(--text-muted);
  }
  .invalid input,
  .invalid textarea {
    border-color: var(--crit);
  }
  .with-unit {
    display: flex;
    align-items: center;
    gap: var(--space-3);
  }
  .unit {
    color: var(--text-muted);
  }
  .toggle-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-4);
    min-height: 44px;
  }
  input[type='checkbox'] {
    appearance: none;
    flex: none;
    position: relative;
    width: 40px;
    height: 24px;
    margin: 0;
    background: var(--surface);
    border: 1px solid var(--border-strong);
    border-radius: 12px;
    cursor: pointer;
  }
  input[type='checkbox']::after {
    content: '';
    position: absolute;
    inset-block-start: 2px;
    inset-inline-start: 2px;
    width: 18px;
    height: 18px;
    background: var(--text-muted);
    border-radius: 50%;
    transition: transform 80ms var(--ease);
  }
  input[type='checkbox']:checked {
    background: var(--surface-raised);
    border-color: var(--text);
  }
  input[type='checkbox']:checked::after {
    background: var(--text);
    transform: translateX(16px);
  }
  .segments {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }
  .seg {
    position: relative;
    display: inline-flex;
    align-items: center;
    min-height: 44px;
    padding: 0 var(--space-4);
    font-weight: 400;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-control);
    cursor: pointer;
  }
  .seg:hover {
    background: var(--surface-raised);
  }
  .seg.on {
    font-weight: 600;
    border-color: var(--text);
    background: var(--surface-raised);
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  .seg input {
    position: absolute;
    opacity: 0;
    inset: 0;
    margin: 0;
    cursor: pointer;
  }
  .seg:has(input:focus-visible) {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  .help {
    color: var(--text-muted);
    font-size: 0.8125rem;
  }
  .err {
    color: var(--crit);
    font-size: 0.8125rem;
  }
  .reset {
    justify-self: start;
    padding: var(--space-2) 0;
    font: inherit;
    font-size: 0.8125rem;
    color: var(--text-muted);
    background: transparent;
    border: 0;
    text-decoration: underline;
    min-height: 32px;
  }
  .reset:hover {
    color: var(--text);
  }
</style>
