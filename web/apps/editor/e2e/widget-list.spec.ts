import { expect, test, type Page } from '@playwright/test';

// Demo agent only (in-memory mock, one page "Home" with Clock and Metric). Never the live agent.
async function openDemo(page: Page): Promise<void> {
  await page.goto('/');
  await page.getByRole('button', { name: 'Preview with demo data' }).click();
  await expect(page.getByRole('group', { name: 'Canvas for page Home' })).toBeVisible();
}

const list = (page: Page) => page.getByRole('region', { name: 'Widgets on this page' });
const row = (page: Page, name: string) => list(page).locator('.entry', { hasText: name });
const pick = (page: Page, name: string) => row(page, name).locator('.pick');

test('lists the widgets of the page as a plain list with no option forms', async ({ page }) => {
  await openDemo(page);
  await expect(list(page).locator('.entry')).toHaveCount(2);
  await expect(row(page, 'Clock')).toContainText(/Clock, \d+ by \d+ cells/);
  await expect(list(page).getByRole('switch')).toHaveCount(0);
  await expect(list(page).locator('[aria-expanded]')).toHaveCount(0);
  await expect(list(page).locator('input, select, textarea')).toHaveCount(0);
});

test('selecting a row selects the widget on the canvas and the right panel follows', async ({ page }) => {
  await openDemo(page);
  await pick(page, 'Clock').click();
  await expect(pick(page, 'Clock')).toHaveAttribute('aria-pressed', 'true');
  await expect(page.locator('.box', { hasText: 'Clock' })).toHaveAttribute('aria-pressed', 'true');
  await expect(page.getByRole('heading', { name: 'Options for Clock' })).toBeVisible();

  await pick(page, 'Metric').click();
  await expect(pick(page, 'Clock')).toHaveAttribute('aria-pressed', 'false');
  await expect(page.getByRole('heading', { name: 'Options for Metric' })).toBeVisible();

  await page.locator('.box', { hasText: 'Clock' }).click();
  await expect(pick(page, 'Clock')).toHaveAttribute('aria-pressed', 'true');
  await expect(page.locator('#inspector').getByRole('tab', { name: 'Look' })).toBeVisible();
});

test('duplicates and removes from the list, with the undo notice, and shows the empty state', async ({ page }) => {
  await openDemo(page);
  await list(page).getByRole('button', { name: 'Duplicate Clock' }).click();
  await expect(list(page).locator('.entry')).toHaveCount(3);
  await list(page).getByRole('button', { name: /^Remove widget Clock/ }).last().click();
  await expect(page.getByRole('button', { name: 'Undo' }).first()).toBeVisible();
  await expect(list(page).locator('.entry')).toHaveCount(2);

  for (const n of ['Clock', 'Metric']) {
    await list(page).getByRole('button', { name: `Remove widget ${n}` }).first().click();
  }
  await expect(list(page).getByText('No widgets on this page yet.')).toBeVisible();
  await expect(list(page).getByText('Pick one from the catalog below.')).toBeVisible();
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
  await expect(list(page).getByText(/Not available on this PC: Needs an NVIDIA/)).toBeVisible();
  await expect(page.locator('#inspector').getByText(/Not available on this PC/)).toBeVisible();
});
