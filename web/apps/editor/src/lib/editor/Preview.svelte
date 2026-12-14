<script lang="ts">
  import type { EditorState } from '../editor.svelte';
  import { PREVIEW_URL, isReadyMessage, layoutMessage, type PreviewStatus } from '../preview';
  import { t } from '../i18n';

  let { ed, enabled, status = $bindable('off') }: { ed: EditorState; enabled: boolean; status?: PreviewStatus } = $props();
  let frame: HTMLIFrameElement | undefined = $state();

  // The panel answers with its own ready message; until then the frame stays hidden, so a missing panel
  // (404 page inside the frame) is never shown to the user.
  $effect(() => {
    if (!enabled || !frame) {
      status = 'off';
      ed.onPreview = null;
      return;
    }
    status = 'waiting';
    let ready = false;
    const target = frame;
    const send = (layout: Record<string, unknown>): void => {
      target.contentWindow?.postMessage(layoutMessage(layout), window.location.origin);
    };
    const onMessage = (ev: MessageEvent): void => {
      if (!isReadyMessage(ev, target.contentWindow, window.location.origin)) return;
      ready = true;
      status = 'ready';
      send(ed.previewLayout());
    };
    window.addEventListener('message', onMessage);
    ed.onPreview = (layout) => {
      if (ready) send(layout);
    };
    const timer = setTimeout(() => {
      if (!ready) status = 'unavailable';
    }, 4000);
    return () => {
      clearTimeout(timer);
      window.removeEventListener('message', onMessage);
      ed.onPreview = null;
    };
  });
</script>

{#if enabled}
  <iframe
    bind:this={frame}
    class:shown={status === 'ready'}
    src={PREVIEW_URL}
    title={t('preview.frameTitle')}
    width="960"
    height="480"
    tabindex="-1"
    inert
  ></iframe>
{/if}

<style>
  iframe {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    border: 0;
    background: var(--bg);
    visibility: hidden;
    pointer-events: none;
  }
  iframe.shown {
    visibility: visible;
  }
</style>
