<script lang="ts">
  import { t, type MessageKey } from '../i18n';
  import { STEP_KINDS, STEP_LABEL, newStep, type Step } from '../shortcuts';

  // An ordered list of steps. The parent owns the array: it is edited in place through the bound prop.
  let { steps = $bindable(), max, legend, help, invalid = false }: { steps: Step[]; max: number; legend: MessageKey; help?: string; invalid?: boolean } = $props();

  function move(i: number, by: -1 | 1): void {
    const j = i + by;
    if (j < 0 || j >= steps.length) return;
    const list = [...steps];
    [list[i], list[j]] = [list[j]!, list[i]!];
    steps = list;
  }
  const placeholder = (kind: Step['kind']): string =>
    kind === 'wait' ? t('sc.f.ms') : kind === 'keys' ? 'Ctrl+Shift+M' : kind === 'launch' ? 'C:\\Windows\\System32\\notepad.exe' : '';
</script>

<fieldset class:invalid>
  <legend>{t(legend)}</legend>
  {#if help}<p class="hint">{help}</p>{/if}
  {#each steps as step, i (i)}
    <div class="row step">
      <select class="input kind" aria-label={t('sc.f.stepKind', { n: i + 1 })} bind:value={step.kind}>
        {#each STEP_KINDS as kind (kind)}
          <option value={kind}>{t(STEP_LABEL[kind])}</option>
        {/each}
      </select>
      <input class="input" type={step.kind === 'wait' ? 'number' : 'text'} min="0" max="3000" aria-label={t('sc.f.stepValue', { n: i + 1 })} placeholder={placeholder(step.kind)} bind:value={step.value} />
      <button type="button" class="btn" aria-label={t('sc.f.up', { n: i + 1 })} disabled={i === 0} onclick={() => move(i, -1)}>{t('auto.up')}</button>
      <button type="button" class="btn" aria-label={t('sc.f.down', { n: i + 1 })} disabled={i === steps.length - 1} onclick={() => move(i, 1)}>{t('auto.down')}</button>
      <button type="button" class="btn btn-danger" aria-label={t('sc.f.removeStep', { n: i + 1 })} onclick={() => (steps = steps.filter((_, n) => n !== i))}>{t('auto.remove')}</button>
    </div>
  {/each}
  <button type="button" class="btn" disabled={steps.length >= max} onclick={() => (steps = [...steps, newStep()])}>{t('sc.f.addStep')}</button>
</fieldset>

<style>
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
  fieldset.invalid legend {
    color: var(--crit);
  }
  .step {
    width: 100%;
  }
  .step .input {
    flex: 1 1 10rem;
    min-width: 0;
  }
  .step .kind {
    flex: 0 1 11rem;
  }
</style>
