<script lang="ts">
  import Page from '../lib/Page.svelte';
  import Empty from '../lib/Empty.svelte';
  import Planned from '../lib/Planned.svelte';
  import { t } from '../lib/i18n';
</script>

<Page title={t('devices.title')} lead={t('devices.lead')}>
  <Empty title={t('devices.empty.title')} body={t('devices.empty.body')} pending />
  <Planned
    label={t('layout.planned')}
    items={[t('devices.planned.usb'), t('devices.planned.wifi'), t('devices.planned.browser')]}
  />
</Page>
