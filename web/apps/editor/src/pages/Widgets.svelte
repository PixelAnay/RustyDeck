<script lang="ts">
  import Page from '../lib/Page.svelte';
  import Empty from '../lib/Empty.svelte';
  import { t } from '../lib/i18n';
</script>

<Page title={t('widgets.title')} lead={t('widgets.lead')}>
  <Empty title={t('widgets.empty.title')} body={t('widgets.empty.body')} pending />
</Page>
