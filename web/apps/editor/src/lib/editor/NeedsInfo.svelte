<script lang="ts">
  import { capsStore } from '../caps-store.svelte';
  import { pendingNeeds, type Manifest } from '../catalog';
  import { t } from '../i18n';
  import type { Options } from '../layout';
  import { capStatus, diagnosticsRoute, needRoute } from '../needs';
  import { hrefFor, labelFor } from '../router';

  // Plain text, not a control: what the widget uses, whether this computer offers it, and where to set it up.
  let { m, options }: { m: Manifest; options?: Options } = $props();

  const needs = $derived(options ? pendingNeeds(m, options) : m.needs);
  const status = $derived(capStatus(m.type, capsStore.caps));
  const diag = diagnosticsRoute();
</script>

{#if needs.length > 0 || status}
  <ul class="needs">
    {#each needs as n, i (n.kind + i)}
      {@const route = needRoute(n)}
      <li>
        <span class="kind">{t(`badge.${n.kind}`)}.</span>
        {t(n.text)}
        {#if route}<a href={hrefFor(route)}>{t('lw.open', { name: labelFor(route) })}</a>{/if}
      </li>
    {/each}
    {#if status}
      <li class="cap" data-state={status.state}>
        {#if status.state === 'ok'}
          <span class="kind">{t('lw.cap.ok')}</span>
        {:else}
          <span class="kind">{t('lw.cap.no', { reason: status.issues.map((i) => i.reason).join(' ') })}</span>
          <a href={hrefFor(diag)}>{t('lw.cap.all')}</a>
        {/if}
      </li>
    {/if}
  </ul>
{/if}

<style>
  .needs {
    display: grid;
    gap: var(--space-1, 0.25rem);
    margin: var(--space-2) 0 0;
    padding: 0;
    list-style: none;
    color: var(--text-muted);
    font-size: 0.8125rem;
  }
  .kind {
    font-weight: 600;
  }
  .cap[data-state='unavailable'] {
    color: var(--text);
  }
  a {
    display: inline-flex;
    align-items: center;
    min-height: 44px;
    color: var(--text);
    text-decoration: underline;
    text-underline-offset: 3px;
  }
</style>
