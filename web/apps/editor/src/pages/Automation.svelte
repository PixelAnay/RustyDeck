<script lang="ts">
  import Page from '../lib/Page.svelte';
  import Empty from '../lib/Empty.svelte';
  import Planned from '../lib/Planned.svelte';
  import { t } from '../lib/i18n';
</script>

<Page title={t('automation.title')} lead={t('automation.lead')}>
  <Empty title={t('automation.empty.title')} body={t('automation.empty.body')} pending />
  <Planned
    label={t('layout.planned')}
    items={[t('automation.planned.actions'), t('automation.planned.rules'), t('automation.planned.push')]}
  />
</Page>
