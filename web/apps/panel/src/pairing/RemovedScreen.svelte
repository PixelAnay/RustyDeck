<script lang="ts">
  import type { Translate } from '@rustydeck/sdk';

  let { t, pcName = null, onpair }: { t: Translate; pcName?: string | null; onpair?: () => void } = $props();
</script>

<main class="removed" role="alert">
  <h1>{t('native.removed.title')}</h1>
  <p>{pcName ? t('native.removed.body', { name: pcName }) : t('native.removed.bodyNoName')}</p>
  {#if onpair}<button class="btn primary" type="button" onclick={onpair}>{t('native.removed.pairAgain')}</button>{/if}
</main>

<style>
  .removed { height: 100%; overflow-y: auto; display: flex; flex-direction: column; justify-content: center; gap: var(--space-4);
    width: 100%; max-width: 26rem; margin-inline: auto; padding: var(--space-6) var(--space-5); }
  .removed .btn { align-self: flex-start; }
  h1 { margin: 0; font-size: var(--fs-value); font-weight: 600; }
  p { margin: 0; font-size: var(--fs-body); color: var(--text-muted); overflow-wrap: anywhere; }
</style>
