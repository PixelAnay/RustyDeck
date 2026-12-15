<script lang="ts">
  import { ALIGNS, BUILTIN_FONTS, BUILTIN_TOKENS, LOOK_RANGES, RANGES, SURFACES, cssVars, fontCss, withField, type Align, type Appearance, type NumberRange, type Surface } from '../appearance';
  import { t, type MessageKey } from '../i18n';
  import { lookContrast, widgetKey } from '../look';
  import type { LookState } from '../look.svelte';
  import ColorControl from './ColorControl.svelte';
  import LookRow from './LookRow.svelte';

  let { look, pageId, widgetId }: { look: LookState; pageId: string; widgetId: string } = $props();

  const key = $derived(widgetKey(pageId, widgetId));
  const own = $derived(look.ownOf(key));
  const inherited = $derived(look.inheritedFor(pageId));
  const effective = $derived<Appearance>({ ...inherited, ...own });
  const contrast = $derived(lookContrast(own, inherited));
  const theme = BUILTIN_TOKENS.graphite;

  const SURFACE_LABEL = { card: 'ap.surface.card', flat: 'ap.surface.flat', borderless: 'ap.surface.borderless' } as const;
  const ALIGN_LABEL = { start: 'lk.align.start', center: 'lk.align.center', end: 'lk.align.end' } as const;

  const byKey = (k: NumberRange['key']): NumberRange => [...RANGES, ...LOOK_RANGES].find((r) => r.key === k) as NumberRange;
  const shapeRanges = [byKey('radius'), byKey('padding'), byKey('gap'), byKey('border'), byKey('opacity')];
  const typeRanges = [byKey('scale'), byKey('valueScale')];

  const fontChoices = $derived([
    ...BUILTIN_FONTS.map((f) => ({ id: f.id, label: t(f.label) })),
    ...look.fonts.map((f) => ({ id: f.family, label: f.family }))
  ]);
  const fontName = (id: string): string => fontChoices.find((f) => f.id === id)?.label ?? id;

  const style = $derived(
    Object.entries(cssVars(effective, fontCss))
      .map(([k, v]) => `${k}:${v}`)
      .join(';')
  );

  const set = (next: Appearance): void => look.set(key, next);
  const num = (r: NumberRange): number => effective[r.key] ?? r.base;
  const colorText = (v: string | undefined): string => (v === undefined ? t('lk.themeDefault') : v === 'transparent' ? t('lk.transparent') : v);
</script>

<div class="look">
  <p class="muted">{t('lk.lead')}</p>

  {#if look.loadError}
    <p class="msg-err" role="alert">{t('auto.err.load', { reason: look.loadError })} <button type="button" class="btn small" onclick={() => look.load()}>{t('save.retry')}</button></p>
  {:else if !look.file}
    <p class="muted" role="status">{t('lk.loading')}</p>
  {:else}
    <div class="sample" data-surface={effective.surface ?? 'card'} data-titles={effective.titles ?? true} {style} role="img" aria-label={t('lk.sample')}>
      <div class="tile">
        <span class="stitle">{t('lk.sample.title')}</span>
        <strong class="value">{t('lk.sample.value')}</strong>
        <span class="body">{t('lk.sample.body')}</span>
        <span class="bar"></span>
      </div>
    </div>

    {#if contrast && !contrast.pass}
      <p class="warn" role="status">{t('lk.contrast', { ratio: contrast.ratio.toFixed(1) })}</p>
    {/if}

    <h3>{t('lk.group.shape')}</h3>
    <LookRow label={t('ap.surface')} id="lk-surface" group custom={own.surface !== undefined} inherited={t(SURFACE_LABEL[inherited.surface ?? 'card'])} onreset={() => set(withField(own, 'surface', undefined))}>
      <div class="segments">
        {#each SURFACES as s (s)}
          <label class="seg" class:on={effective.surface === s || (effective.surface === undefined && s === 'card')}>
            <input type="radio" name="lk-surface" value={s} checked={(effective.surface ?? 'card') === s} onchange={() => set(withField(own, 'surface', s as Surface))} />
            <span>{t(SURFACE_LABEL[s])}</span>
          </label>
        {/each}
      </div>
    </LookRow>
    {#each shapeRanges as r (r.key)}
      <LookRow label={t(r.label)} id={`lk-${r.key}`} custom={own[r.key] !== undefined} inherited={`${inherited[r.key] ?? r.base} ${r.unit}`} onreset={() => set(withField(own, r.key, undefined))}>
        <div class="slider">
          <input id={`lk-${r.key}`} type="range" min={r.min} max={r.max} step={r.step} value={num(r)} aria-valuetext={`${num(r)} ${r.unit}`} oninput={(e) => set(withField(own, r.key, Number(e.currentTarget.value)))} />
          <output for={`lk-${r.key}`}>{num(r)} {r.unit}</output>
        </div>
      </LookRow>
    {/each}

    <h3>{t('lk.group.color')}</h3>
    <LookRow label={t('lk.background')} id="lk-background" custom={own.background !== undefined} inherited={colorText(inherited.background)} onreset={() => set(withField(own, 'background', undefined))}>
      <ColorControl id="lk-background" name={t('lk.background')} value={effective.background} fallback={theme.surface} transparent onset={(v) => set(withField(own, 'background', v))} />
    </LookRow>
    <LookRow label={t('lk.text')} id="lk-text" custom={own.text !== undefined} inherited={colorText(inherited.text)} onreset={() => set(withField(own, 'text', undefined))}>
      <ColorControl id="lk-text" name={t('lk.text')} value={effective.text} fallback={theme.text} onset={(v) => set(withField(own, 'text', v))} />
    </LookRow>
    <LookRow label={t('lk.accent')} id="lk-accent" custom={own.accent !== undefined} inherited={colorText(inherited.accent)} onreset={() => set(withField(own, 'accent', undefined))}>
      <ColorControl id="lk-accent" name={t('lk.accent')} value={effective.accent} fallback={theme.accent} onset={(v) => set(withField(own, 'accent', v))} />
    </LookRow>

    <h3>{t('lk.group.type')}</h3>
    <LookRow label={t('ap.font')} id="lk-font" custom={own.font !== undefined} inherited={fontName(inherited.font ?? 'system')} onreset={() => set(withField(own, 'font', undefined))}>
      <select id="lk-font" class="input" value={effective.font ?? 'system'} onchange={(e) => set(withField(own, 'font', e.currentTarget.value))}>
        {#each fontChoices as f (f.id)}<option value={f.id}>{f.label}</option>{/each}
      </select>
    </LookRow>
    {#each typeRanges as r (r.key)}
      <LookRow label={t(r.key === 'scale' ? 'lk.textScale' : r.label)} id={`lk-${r.key}`} custom={own[r.key] !== undefined} inherited={`${inherited[r.key] ?? r.base} ${r.unit}`} onreset={() => set(withField(own, r.key, undefined))}>
        <div class="slider">
          <input id={`lk-${r.key}`} type="range" min={r.min} max={r.max} step={r.step} value={num(r)} aria-valuetext={`${num(r)} ${r.unit}`} oninput={(e) => set(withField(own, r.key, Number(e.currentTarget.value)))} />
          <output for={`lk-${r.key}`}>{num(r)} {r.unit}</output>
        </div>
      </LookRow>
    {/each}
    <LookRow label={t('lk.align')} id="lk-align" group custom={own.align !== undefined} inherited={t(ALIGN_LABEL[inherited.align ?? 'start'])} onreset={() => set(withField(own, 'align', undefined))}>
      <div class="segments">
        {#each ALIGNS as a (a)}
          <label class="seg" class:on={(effective.align ?? 'start') === a}>
            <input type="radio" name="lk-align" value={a} checked={(effective.align ?? 'start') === a} onchange={() => set(withField(own, 'align', a as Align))} />
            <span>{t(ALIGN_LABEL[a] as MessageKey)}</span>
          </label>
        {/each}
      </div>
    </LookRow>
    <LookRow label={t('lk.titles')} id="lk-titles" custom={own.titles !== undefined} inherited={t(inherited.titles === false ? 'lk.off' : 'lk.on')} onreset={() => set(withField(own, 'titles', undefined))}>
      <input id="lk-titles" type="checkbox" role="switch" class="sw" checked={effective.titles ?? true} onchange={(e) => set(withField(own, 'titles', e.currentTarget.checked))} />
    </LookRow>

    <div class="foot">
      <button type="button" class="btn small" disabled={Object.keys(own).length === 0} onclick={() => look.resetAll(key)}>{t('lk.resetAll')}</button>
      {#if look.undo}
        <p class="notice" role="status">
          {t('lk.resetDone')}
          <button type="button" class="btn small" onclick={() => look.undoReset()}>{t('lk.undo')}</button>
        </p>
      {/if}
      {#if look.status === 'error'}
        <p class="msg-err" role="alert">{look.errorText} <button type="button" class="btn small" onclick={() => look.retry()}>{t('save.retry')}</button></p>
      {:else}
        <p class="muted" role="status" data-testid="look-status">{look.status === 'saved' ? t('save.saved') : look.status === 'pending' ? t('save.pending') : t('save.saving')}</p>
      {/if}
    </div>
  {/if}
</div>

<style>
  .look {
    display: grid;
    gap: var(--space-4);
    min-width: 0;
  }
  h3 {
    margin: var(--space-2) 0 0;
    padding-top: var(--space-3);
    border-top: var(--line-soft);
    font-size: 0.75rem;
    font-weight: 600;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--text-muted);
  }
  .muted {
    margin: 0;
    color: var(--text-muted);
    font-size: 0.8125rem;
  }
  .warn {
    margin: 0;
    padding: var(--space-3);
    border: var(--line);
    border-color: var(--warn);
    font-size: 0.8125rem;
  }
  .notice {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2) var(--space-3);
    margin: 0;
    font-size: 0.8125rem;
  }
  .foot {
    display: grid;
    gap: var(--space-3);
    justify-items: start;
    padding-top: var(--space-3);
    border-top: var(--line-soft);
  }
  .btn.small {
    padding: 0 var(--space-4);
  }
  .slider {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    min-height: 44px;
  }
  .slider input {
    accent-color: var(--accent);
    flex: 1;
    min-width: 0;
    min-height: 44px;
  }
  output {
    min-width: 3.5rem;
    text-align: end;
    font-variant-numeric: tabular-nums;
    font-size: 0.8125rem;
  }
  select {
    width: 100%;
    min-height: 44px;
    padding: var(--space-3) var(--space-4);
    font: inherit;
    color: var(--text);
    background: var(--surface);
    border: var(--line);
    border-radius: 0;
  }
  select:focus-visible {
    border-color: var(--accent);
  }
  .sw {
    justify-self: start;
    min-height: 44px;
    min-width: 44px;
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
    font-size: 0.8125rem;
    color: var(--text-muted);
    border: var(--line-soft);
    cursor: pointer;
  }
  .seg:hover {
    color: var(--text);
    background: var(--surface-raised);
  }
  .seg.on {
    font-weight: 600;
    color: var(--text);
    border: var(--line);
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

  /* The sample draws the look with the same CSS variables the panel reads. */
  .sample {
    display: grid;
    padding: var(--space-4);
    background: var(--bg);
    border: var(--line);
    font-family: var(--font, inherit);
    font-size: calc(0.875rem * var(--scale, 1));
  }
  @media (min-width: 900px) {
    .sample {
      position: sticky;
      top: 0;
      z-index: 1;
    }
  }
  .tile {
    display: grid;
    gap: var(--space-2);
    justify-items: var(--card-align, start);
    padding: var(--card-padding, 12px);
    color: var(--text);
    background: var(--card-bg, var(--surface));
    border: var(--card-border, 1px) dotted var(--border-strong);
    border-radius: var(--radius-card, 0);
    opacity: var(--card-opacity, 1);
  }
  .sample[data-surface='flat'] .tile {
    border-color: transparent;
  }
  .sample[data-surface='borderless'] .tile {
    border-color: transparent;
    background: transparent;
  }
  .sample[data-titles='false'] .stitle {
    display: none;
  }
  .stitle,
  .body {
    color: var(--text);
  }
  .value {
    font-size: calc(1.5rem * var(--value-scale, 1));
    font-weight: 600;
    line-height: 1.1;
  }
  .bar {
    display: block;
    width: 3rem;
    height: 3px;
    background: var(--accent);
  }
</style>
