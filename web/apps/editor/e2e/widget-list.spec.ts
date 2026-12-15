import { expect, test, type Page } from '@playwright/test';

// Demo agent only (in-memory mock, one page "Home" with Clock and Metric). Never the live agent.
async function openDemo(page: Page): Promise<void> {
  await page.goto('/');
  await page.getByRole('button', { name: 'Preview with demo data' }).click();
  await expect(page.getByRole('group', { name: 'Canvas for page Home' })).toBeVisible();
}

const box = (page: Page, name: string) => page.locator('.box', { hasText: name });

test('the left panel has pages and the catalog, and no second widget list', async ({ page }) => {
  await openDemo(page);
  const left = page.getByRole('complementary', { name: 'Pages and widgets' });
  await expect(left.getByRole('region', { name: 'Add a widget' })).toBeVisible();
  await expect(page.getByRole('region', { name: 'Widgets on this page' })).toHaveCount(0);
  await expect(page.getByText('Widgets on this page')).toHaveCount(0);
});

test('selecting a widget on the canvas opens it in the right panel', async ({ page }) => {
  await openDemo(page);
  await box(page, 'Clock').click();
  await expect(box(page, 'Clock')).toHaveAttribute('aria-pressed', 'true');
  await expect(page.getByRole('heading', { name: 'Options for Clock' })).toBeVisible();
  await expect(page.locator('#inspector').getByRole('tab', { name: 'Look' })).toBeVisible();

  await box(page, 'Metric').click();
  await expect(box(page, 'Clock')).toHaveAttribute('aria-pressed', 'false');
  await expect(page.getByRole('heading', { name: 'Options for Metric' })).toBeVisible();
});

test('tells the truth about what this PC can do and links to where things are set up', async ({ page }) => {
  await openDemo(page);
  await expect(page.getByText('Needs access')).toHaveCount(0);

  const catalog = page.getByRole('region', { name: 'Add a widget' });
  const search = page.getByLabel('Search widgets and pages');

  await search.fill('volume');
  await expect(catalog.locator('[data-type=volume]').getByText('Uses this PC.')).toBeVisible();
  await expect(catalog.locator('[data-type=volume]').getByText('Works on this PC')).toBeVisible();

  await search.fill('gpu');
  await expect(catalog.getByText(/Not available on this PC: Needs an NVIDIA/)).toBeVisible();
  await expect(catalog.getByRole('link', { name: 'See what this PC can do' })).toHaveAttribute('href', '#/diagnostics');

  await search.fill('home assistant');
  await expect(catalog.getByRole('link', { name: 'Open Plugins' })).toHaveAttribute('href', '#/plugins');

  await search.fill('weather');
  await expect(catalog.getByRole('link', { name: 'Open Settings' })).toHaveAttribute('href', '#/settings');

  await search.fill('gpu');
  await page.getByRole('button', { name: 'Add GPU to this page' }).click();
  await expect(page.locator('#inspector').getByText(/Not available on this PC/)).toBeVisible();
});
