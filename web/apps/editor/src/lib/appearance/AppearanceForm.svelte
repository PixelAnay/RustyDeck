<script lang="ts">
  import { t } from '../i18n';
  import { BUILTIN_FONTS, RANGES, SURFACES, cssVars, withField, type Appearance, type FontEntry, type Surface } from '../appearance';

  // One level of appearance. Every field can inherit: unchecking "Inherit" gives the field its own value.
  let {
    value,
    fonts,
    onchange,
    idPrefix
  }: { value: Appearance; fonts: FontEntry[]; onchange: (next: Appearance) => void; idPrefix: string } = $props();

  const SURFACE_LABEL = { card: 'ap.surface.card', flat: 'ap.surface.flat', borderless: 'ap.surface.borderless' } as const;

  const fontChoices = $derived([
    ...BUILTIN_FONTS.map((f) => ({ id: f.id, label: t(f.label) })),
    ...fonts.map((f) => ({ id: f.family, label: f.family }))
  ]);
  const style = $derived(
    Object.entries(cssVars(value, (id) => (id === 'system' ? 'system-ui, sans-serif' : id === 'mono' ? 'ui-monospace, Consolas, monospace' : `"${id}", system-ui, sans-serif`)))
      .map(([k, v]) => `${k}:${v}`)
      .join(';')
  );
</script>

<div class="stack">
  <div class="grid">
    <div class="ctl">
      <label for={`${idPrefix}-font`}>{t('ap.font')}</label>
      <select id={`${idPrefix}-font`} class="input" disabled={value.font === undefined} value={value.font ?? 'system'} onchange={(e) => onchange(withField(value, 'font', e.currentTarget.value))}>
        {#each fontChoices as f (f.id)}<option value={f.id}>{f.label}</option>{/each}
      </select>
      <label class="inherit">
        <input type="checkbox" checked={value.font === undefined} onchange={(e) => onchange(withField(value, 'font', e.currentTarget.checked ? undefined : 'system'))} />
        <span>{t('ap.inherit')}</span>
      </label>
    </div>

    {#each RANGES as r (r.key)}
      <div class="ctl">
        <label for={`${idPrefix}-${r.key}`}>{t(r.label)}</label>
        <div class="slider">
          <input
            id={`${idPrefix}-${r.key}`}
            type="range"
            min={r.min}
            max={r.max}
            step={r.step}
            disabled={value[r.key] === undefined}
            value={value[r.key] ?? r.base}
            oninput={(e) => onchange(withField(value, r.key, Number(e.currentTarget.value)))}
          />
          <output for={`${idPrefix}-${r.key}`}>{value[r.key] ?? r.base} {r.unit}</output>
        </div>
        <label class="inherit">
          <input type="checkbox" checked={value[r.key] === undefined} onchange={(e) => onchange(withField(value, r.key, e.currentTarget.checked ? undefined : r.base))} />
          <span>{t('ap.inherit')}</span>
        </label>
      </div>
    {/each}

    <div class="ctl">
      <label for={`${idPrefix}-surface`}>{t('ap.surface')}</label>
      <select id={`${idPrefix}-surface`} class="input" disabled={value.surface === undefined} value={value.surface ?? 'card'} onchange={(e) => onchange(withField(value, 'surface', e.currentTarget.value as Surface))}>
        {#each SURFACES as s (s)}<option value={s}>{t(SURFACE_LABEL[s])}</option>{/each}
      </select>
      <label class="inherit">
        <input type="checkbox" checked={value.surface === undefined} onchange={(e) => onchange(withField(value, 'surface', e.currentTarget.checked ? undefined : 'card'))} />
        <span>{t('ap.inherit')}</span>
      </label>
    </div>
  </div>

  <div class="sample" data-surface={value.surface ?? 'card'} {style} aria-label={t('ap.preview')} role="img">
    <div class="tile"><strong>{t('ap.preview.title')}</strong><span>{t('ap.preview.body')}</span></div>
    <div class="tile"><strong>{t('ap.preview.title')}</strong><span>{t('ap.preview.body')}</span></div>
  </div>
</div>

<style>
  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(15rem, 1fr));
    gap: var(--space-5);
  }
  .ctl {
    display: grid;
    gap: var(--space-2);
    align-content: start;
  }
  .slider {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    min-height: 44px;
  }
  .slider input {
    flex: 1;
    min-width: 0;
  }
  output {
    min-width: 4.5rem;
    text-align: end;
    font-variant-numeric: tabular-nums;
  }
  .inherit {
    display: inline-flex;
    align-items: center;
    gap: var(--space-3);
    min-height: 32px;
    color: var(--text-muted);
  }
  .sample {
    display: flex;
    gap: var(--grid-gap, 12px);
    padding: var(--space-5);
    background: var(--bg);
    border: 1px dashed var(--border-strong);
    border-radius: var(--radius-control);
    font-family: var(--font);
    font-size: calc(0.875rem * var(--scale, 1));
  }
  .tile {
    display: grid;
    gap: var(--space-2);
    flex: 1;
    padding: var(--card-padding, 16px);
    background: var(--surface);
    border: var(--card-border, 1px) solid var(--border);
    border-radius: var(--radius-card);
  }
  .sample[data-surface='flat'] .tile {
    border-color: transparent;
  }
  .sample[data-surface='borderless'] .tile {
    border-color: transparent;
    background: transparent;
  }
  .tile span {
    color: var(--text-muted);
  }
</style>
