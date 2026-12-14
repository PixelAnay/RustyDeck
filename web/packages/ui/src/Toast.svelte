<script lang="ts">
  import Icon from './Icon.svelte';
  import type { IconName } from './icon-names';

  type Kind = 'info' | 'ok' | 'warn' | 'crit';
  let { kind = 'info', text, closeLabel, onclose }: { kind?: Kind; text: string; closeLabel: string; onclose: () => void } = $props();
  const icons: Record<Kind, IconName> = { info: 'bell', ok: 'check-circle-fill', warn: 'warning-fill', crit: 'warning-circle' };
</script>

<div class="toast" data-kind={kind} role={kind === 'crit' ? 'alert' : 'status'}>
  <span class="mark"><Icon name={icons[kind]} size={24} /></span>
  <span class="text">{text}</span>
  <button class="btn quiet" type="button" aria-label={closeLabel} onclick={onclose}><Icon name="x" size={20} /></button>
</div>

<style>
  /* Text stays --text on --surface-raised. Status color is on the icon only (contrast, DESIGN.md section 3.3). */
  .toast { display: flex; align-items: center; gap: var(--space-3); background: var(--surface-raised); border: 1px solid var(--border);
    border-radius: var(--radius-sheet); padding: var(--space-3) var(--space-3) var(--space-3) var(--space-4);
    animation: toast-in var(--dur-toast) var(--ease) 1; }
  .text { flex: 1; min-width: 0; font-size: var(--fs-body); overflow-wrap: anywhere; }
  .mark { display: inline-flex; color: var(--text-muted); }
  [data-kind='ok'] .mark { color: var(--ok); }
  [data-kind='warn'] .mark { color: var(--warn); }
  [data-kind='crit'] .mark { color: var(--crit); }
  @keyframes toast-in { from { transform: translateY(-100%); } to { transform: translateY(0); } }
</style>
