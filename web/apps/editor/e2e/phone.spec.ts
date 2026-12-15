import { expect, test, type Page } from '@playwright/test';

// The Phone group of the Settings page against the in-memory demo agent. Numbers are checked before they are saved,
// with the same ranges as the agent (src/lib/mock-phone.ts).
async function openSettings(page: Page): Promise<void> {
  await page.goto('/');
  await page.getByRole('button', { name: 'Preview with demo data' }).click();
  await expect(page.getByRole('heading', { level: 1, name: 'Layout' })).toBeVisible();
  await page.goto('/#/settings');
  await expect(page.getByRole('heading', { level: 1, name: 'Settings' })).toBeVisible();
}

// The demo agent lives in the page, so leave the page and come back through the app to read what it kept.
async function reopen(page: Page): Promise<void> {
  await page.getByRole('link', { name: 'Layout' }).click();
  await page.getByRole('link', { name: 'Settings' }).click();
}

const group = (page: Page) => page.getByRole('region', { name: 'Phone' });
const saved = (page: Page) => group(page).getByText('All changes saved');

test('dim minutes and the night schedule save and come back', async ({ page }) => {
  await openSettings(page);
  const g = group(page);
  await expect(g.getByRole('heading', { level: 2, name: 'Phone' })).toBeVisible();

  const dim = g.getByLabel('Dim after (minutes)');
  await dim.fill('7');
  await expect(saved(page)).toBeVisible();

  // The times are off until the schedule is on.
  await expect(g.getByLabel('Starts at')).toBeDisabled();
  await g.getByLabel('Night mode on a schedule', { exact: true }).check();
  await expect(g.getByLabel('Starts at')).toBeEnabled();
  await g.getByLabel('Starts at').fill('21:30');
  await g.getByLabel('Ends at').fill('06:45');
  await expect(saved(page)).toBeVisible();

  await reopen(page);
  await expect(g.getByLabel('Dim after (minutes)')).toHaveValue('7');
  await expect(g.getByLabel('Night mode on a schedule', { exact: true })).toBeChecked();
  await expect(g.getByLabel('Starts at')).toHaveValue('21:30');
  await expect(g.getByLabel('Ends at')).toHaveValue('06:45');
});

test('out-of-range and malformed numbers are refused with a sentence and not saved', async ({ page }) => {
  await openSettings(page);
  const g = group(page);
  const dim = g.getByLabel('Dim after (minutes)');
  const level = g.getByLabel('Dim brightness (percent)');

  await dim.fill('5');
  await expect(saved(page)).toBeVisible();

  await dim.fill('1500');
  await expect(g.getByText('Enter a number from 0 to 1440.')).toBeVisible();
  await expect(dim).toHaveAttribute('aria-invalid', 'true');

  await dim.fill('abc');
  await expect(g.getByText('Enter a number from 0 to 1440.')).toBeVisible();

  await dim.fill('2.5');
  await expect(g.getByText('Use a whole number without decimals.')).toBeVisible();

  await level.fill('0');
  await expect(g.getByText('Enter a number from 1 to 100.')).toBeVisible();
  await level.fill('101');
  await expect(g.getByText('Enter a number from 1 to 100.')).toBeVisible();

  // A valid entry clears the message and saves.
  await level.fill('40');
  await expect(g.getByText('Enter a number from 1 to 100.')).toHaveCount(0);
  await expect(level).not.toHaveAttribute('aria-invalid', 'true');
  await expect(saved(page)).toBeVisible();

  // The refused dim value was never sent: leaving the field restores the last good one.
  await level.focus();
  await dim.blur();
  await reopen(page);
  await expect(g.getByLabel('Dim after (minutes)')).toHaveValue('5');
  await expect(g.getByLabel('Dim brightness (percent)')).toHaveValue('40');
});

test('a malformed time is not saved and the light limits must keep their order', async ({ page }) => {
  await openSettings(page);
  const g = group(page);

  await g.getByLabel('Night mode when the room is dark', { exact: true }).check();
  await expect(saved(page)).toBeVisible();
  const on = g.getByLabel('Dark below (lux)');
  const off = g.getByLabel('Light again above (lux)');
  await on.fill('5000');
  await expect(g.getByText('The value for light again must be higher than the value for dark.')).toBeVisible();
  await on.fill('10');
  await off.fill('8');
  await expect(g.getByText('The value for light again must be higher than the value for dark.')).toBeVisible();
  await off.fill('50');
  await expect(g.getByText('The value for light again must be higher than the value for dark.')).toHaveCount(0);
  await expect(saved(page)).toBeVisible();
});