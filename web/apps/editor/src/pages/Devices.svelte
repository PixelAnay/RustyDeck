<script lang="ts">
  import Page from '../lib/Page.svelte';
  import Empty from '../lib/Empty.svelte';
  import Planned from '../lib/Planned.svelte';
  import { t } from '../lib/i18n';
  import { WELCOME_HASH } from '../lib/router';
</script>

<Page title={t('devices.title')} lead={t('devices.lead')}>
  <Empty title={t('devices.empty.title')} body={t('devices.empty.body')} pending />
  <Planned
    label={t('layout.planned')}
    items={[t('devices.planned.usb'), t('devices.planned.wifi'), t('devices.planned.browser')]}
  />
  <p><a class="btn" href={WELCOME_HASH}>{t('devices.setup')}</a></p>
</Page>

<style>
  a.btn {
    text-decoration: none;
    color: var(--text);
  }
</style>
