<script lang="ts">
  import { t } from '../i18n';
  import { encodeQr, type QrCode } from '../qr';

  // The QR code is drawn here from the text, so nothing about the pairing leaves the page.
  // Colors are fixed (--qr-ink on --qr-paper): scanners need dark modules on a light field in every theme.
  let { text }: { text: string } = $props();

  let code = $state<QrCode | null>(null);
  let failed = $state(false);

  $effect(() => {
    const current = text;
    code = null;
    failed = false;
    encodeQr(current).then(
      (result) => {
        if (current === text) code = result;
      },
      () => {
        if (current === text) failed = true;
      }
    );
  });

  const quiet = 4;
</script>

<div class="qr">
  {#if code}
    <svg
      viewBox="{-quiet} {-quiet} {code.size + quiet * 2} {code.size + quiet * 2}"
      width="216"
      height="216"
      role="img"
      aria-label={t('pair.qr.label')}
      shape-rendering="crispEdges"
    >
      <rect x={-quiet} y={-quiet} width={code.size + quiet * 2} height={code.size + quiet * 2} fill="var(--qr-paper)" />
      <path d={code.path} fill="var(--qr-ink)" />
    </svg>
  {:else if failed}
    <p class="note" role="alert">{t('pair.qr.error')}</p>
  {:else}
    <p class="note" role="status">{t('pair.qr.loading')}</p>
  {/if}
</div>

<style>
  .qr {
    display: grid;
    place-items: center;
    width: 216px;
    height: 216px;
    max-width: 100%;
    border-radius: var(--radius-control);
  }
  svg {
    display: block;
    max-width: 100%;
    height: auto;
    border-radius: var(--radius-control);
  }
  .note {
    color: var(--text-muted);
    text-align: center;
    padding: var(--space-3);
  }
</style>
