<script lang="ts">
  import Page from '../lib/Page.svelte';
  import Empty from '../lib/Empty.svelte';
  import { t } from '../lib/i18n';
</script>

<Page title={t('plugins.title')} lead={t('plugins.lead')}>
  <Empty title={t('plugins.empty.title')} body={t('plugins.empty.body')} pending />
</Page>
