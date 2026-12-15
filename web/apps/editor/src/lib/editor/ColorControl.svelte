<script lang="ts">
  import { isHex } from '../appearance';
  import { t } from '../i18n';

  // A color picker and a hex field that stay in step. Only a valid #rrggbb is reported; "transparent" is optional.
  let {
    id,
    name,
    value,
    fallback,
    transparent = false,
    onset
  }: { id: string; name: string; value: string | undefined; fallback: string; transparent?: boolean; onset: (v: string) => void } = $props();

  let draft = $state('');
  $effect(() => {
    draft = value !== undefined && value !== 'transparent' ? value : '';
  });
  const bad = $derived(draft !== '' && !isHex(draft));
  const swatch = $derived(value !== undefined && isHex(value) ? value : fallback);

  function typed(text: string): void {
    draft = text;
    const v = text.startsWith('#') ? text : `#${text}`;
    if (isHex(v)) onset(v.toLowerCase());
  }
</script>

<div class="color">
  <input {id} type="color" class="picker" value={swatch} aria-label={t('lk.pick', { name })} oninput={(e) => onset(e.currentTarget.value)} />
  <input
    type="text"
    class="hex"
    maxlength="7"
    spellcheck="false"
    autocomplete="off"
    placeholder={fallback}
    aria-label={t('lk.hex', { name })}
    aria-invalid={bad}
    aria-describedby={bad ? `${id}-err` : undefined}
    value={draft}
    oninput={(e) => typed(e.currentTarget.value.trim())}
  />
  {#if transparent}
    <button type="button" class="btn small" aria-pressed={value === 'transparent'} onclick={() => onset('transparent')}>{t('lk.transparent')}</button>
  {/if}
</div>
{#if bad}<p class="err" id={`${id}-err`}>{t('lk.hexErr')}</p>{/if}

<style>
  .color {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
  }
  .picker {
    width: 44px;
    height: 44px;
    padding: 2px;
    background: var(--surface);
    border: var(--line);
    border-radius: 0;
  }
  .hex {
    width: 7.5rem;
    min-height: 44px;
    padding: 0 var(--space-3);
    font: inherit;
    font-family: var(--font-mono);
    color: var(--text);
    background: var(--surface);
    border: var(--line);
    border-radius: 0;
  }
  .hex:focus-visible {
    border-color: var(--accent);
  }
  .hex[aria-invalid='true'] {
    border-color: var(--crit);
  }
  button[aria-pressed='true'] {
    font-weight: 600;
    border-color: var(--accent);
    box-shadow: inset 0 -2px 0 var(--accent);
  }
  .err {
    margin: 0;
    color: var(--crit);
    font-size: 0.8125rem;
  }
</style>
