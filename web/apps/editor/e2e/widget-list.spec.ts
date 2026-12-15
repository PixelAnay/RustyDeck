import { expect, test, type Page } from '@playwright/test';

// Demo agent only (in-memory mock, one page "Home" with Clock and Metric). Never the live agent.
async function openDemo(page: Page): Promise<void> {
  await page.goto('/');
  await page.getByRole('button', { name: 'Preview with demo data' }).click();
  await expect(page.getByRole('group', { name: 'Canvas for page Home' })).toBeVisible();
}

const list = (page: Page) => page.getByRole('region', { name: 'Widgets on this page' });
const head = (page: Page, name: string) => list(page).getByRole('button', { name: new RegExp(`^${name}`) });

test('lists the widgets of the page and expands one in place to its options', async ({ page }) => {
  await openDemo(page);
  await expect(list(page).locator('.entry')).toHaveCount(2);
  const clock = head(page, 'Clock');
  await expect(clock).toHaveAttribute('aria-expanded', 'false');
  await clock.focus();
  await page.keyboard.press('Enter');
  await expect(clock).toHaveAttribute('aria-expanded', 'true');
  await expect(page.getByRole('heading', { name: 'Options for Clock' })).toBeVisible();

  await list(page).getByRole('switch', { name: 'Show seconds' }).check();
  await expect(page.getByText('All changes saved')).toBeVisible();
  await expect(page.locator('#inspector').getByRole('switch', { name: 'Show seconds' })).toBeChecked();
  await expect(list(page).getByRole('button', { name: 'Show on canvas' })).toBeVisible();
});

test('keeps selection in sync and opens one entry at a time', async ({ page }) => {
  await openDemo(page);
  await head(page, 'Clock').click();
  await head(page, 'Metric').click();
  await expect(head(page, 'Clock')).toHaveAttribute('aria-expanded', 'false');
  await expect(head(page, 'Metric')).toHaveAttribute('aria-expanded', 'true');
  await expect(page.locator('.box', { hasText: 'Metric' })).toHaveAttribute('aria-pressed', 'true');

  await page.locator('.box', { hasText: 'Clock' }).click();
  await expect(head(page, 'Clock')).toHaveAttribute('aria-expanded', 'true');
  await expect(head(page, 'Metric')).toHaveAttribute('aria-expanded', 'false');

  await head(page, 'Clock').click();
  await expect(head(page, 'Clock')).toHaveAttribute('aria-expanded', 'false');
});

test('duplicates and removes from the list, with the undo notice, and shows the empty state', async ({ page }) => {
  await openDemo(page);
  await head(page, 'Clock').click();
  await list(page).getByRole('button', { name: 'Duplicate' }).click();
  await expect(list(page).locator('.entry')).toHaveCount(3);
  await list(page).getByRole('button', { name: 'Remove widget' }).click();
  await expect(page.getByRole('button', { name: 'Undo' }).first()).toBeVisible();
  await expect(list(page).locator('.entry')).toHaveCount(2);

  for (const n of ['Clock', 'Metric']) {
    await head(page, n).click();
    await list(page).getByRole('button', { name: 'Remove widget' }).click();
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
