import { expect, test, type Page } from '@playwright/test';

// Demo agent only (in-memory mock, one page "Home" with Clock and Metric). Never the live agent.
async function openLook(page: Page, widget = 'Clock'): Promise<void> {
  await page.goto('/');
  await page.getByRole('button', { name: 'Preview with demo data' }).click();
  await expect(page.getByRole('group', { name: 'Canvas for page Home' })).toBeVisible();
  await page.getByRole('region', { name: 'Widgets on this page' }).locator('.entry', { hasText: widget }).locator('.pick').click();
  await page.locator('#inspector').getByRole('tab', { name: 'Look' }).click();
  await expect(page.locator('#inspector').getByRole('tabpanel')).toContainText('Change how this one widget looks');
}

const insp = (page: Page) => page.locator('#inspector');
const status = (page: Page) => insp(page).getByTestId('look-status');

test('the inspector has Options and Look tabs that follow the arrow keys', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'Preview with demo data' }).click();
  await page.locator('.box', { hasText: 'Clock' }).click();
  const tabs = insp(page).getByRole('tablist', { name: 'Widget settings' });
  const options = tabs.getByRole('tab', { name: 'Options' });
  const look = tabs.getByRole('tab', { name: 'Look' });
  await expect(options).toHaveAttribute('aria-selected', 'true');
  await expect(insp(page).getByRole('switch', { name: 'Show seconds' })).toBeVisible();
  await options.focus();
  await page.keyboard.press('ArrowRight');
  await expect(look).toHaveAttribute('aria-selected', 'true');
  await expect(look).toBeFocused();
  await expect(insp(page).getByRole('tabpanel')).toHaveAttribute('aria-labelledby', 'insp-tab-look');
  await page.keyboard.press('ArrowLeft');
  await expect(options).toBeFocused();
  await expect(insp(page).getByRole('switch', { name: 'Show seconds' })).toBeVisible();
});

test('changes surface, opacity and a color, saves them, and resets each one', async ({ page }) => {
  await openLook(page);
  await expect(insp(page).getByText('Inherit: Card')).toBeVisible();
  await insp(page).getByRole('radio', { name: 'Flat' }).check({ force: true });
  await expect(insp(page).getByRole('radio', { name: 'Flat' })).toBeChecked();
  await expect(insp(page).getByRole('button', { name: 'Reset Surface' })).toBeVisible();

  await insp(page).locator('#lk-opacity').fill('60');
  await expect(insp(page).locator('output[for=lk-opacity]')).toHaveText('60 %');
  await expect(insp(page).getByRole('button', { name: 'Reset Opacity' })).toBeVisible();

  await insp(page).getByLabel('Accent color as hex').fill('#22aa66');
  await expect(insp(page).getByRole('button', { name: 'Reset Accent color' })).toBeVisible();
  await expect(insp(page).getByRole('img', { name: 'Sample of this widget look' })).toHaveCSS('--accent', '#22aa66');

  await expect(status(page)).toHaveText('All changes saved');

  await insp(page).getByRole('button', { name: 'Reset Surface' }).click();
  await expect(insp(page).getByRole('button', { name: 'Reset Surface' })).toHaveCount(0);
  await expect(insp(page).getByRole('radio', { name: 'Card' })).toBeChecked();
  await insp(page).getByRole('button', { name: 'Reset Opacity' }).click();
  await expect(insp(page).locator('output[for=lk-opacity]')).toHaveText('100 %');
  await expect(status(page)).toHaveText('All changes saved');
});

test('a hex that is not a color is flagged and not saved', async ({ page }) => {
  await openLook(page);
  const hex = insp(page).getByLabel('Text color as hex');
  await hex.fill('#12');
  await expect(insp(page).getByText('Use a color like #1a2b3c.')).toBeVisible();
  await expect(hex).toHaveAttribute('aria-invalid', 'true');
  await expect(insp(page).getByRole('button', { name: 'Reset Text color' })).toHaveCount(0);
});

test('warns when text and background are hard to read together', async ({ page }) => {
  await openLook(page);
  await expect(insp(page).getByText(/hard to read/)).toHaveCount(0);
  await insp(page).getByLabel('Background color as hex').fill('#ffffff');
  await expect(insp(page).getByText(/Text on this background is hard to read: 1\.\d to 1, needs 4\.5 to 1/)).toBeVisible();
  await insp(page).getByLabel('Text color as hex').fill('#000000');
  await expect(insp(page).getByText(/hard to read/)).toHaveCount(0);
  await insp(page).getByRole('button', { name: 'Transparent' }).click();
  await expect(insp(page).getByRole('button', { name: 'Transparent' })).toHaveAttribute('aria-pressed', 'true');
});

test('reset all looks clears the widget and can be undone', async ({ page }) => {
  await openLook(page, 'Metric');
  await insp(page).getByRole('radio', { name: 'No border' }).check({ force: true });
  await insp(page).getByRole('radio', { name: 'End' }).check({ force: true });
  await insp(page).getByRole('switch', { name: 'Show title' }).uncheck();
  const all = insp(page).getByRole('button', { name: 'Reset all looks for this widget' });
  await expect(all).toBeEnabled();
  await all.click();
  await expect(all).toBeDisabled();
  await expect(insp(page).getByText('The look of this widget is back to inherit.')).toBeVisible();
  await expect(insp(page).getByRole('radio', { name: 'Card' })).toBeChecked();
  await insp(page).getByRole('button', { name: 'Undo reset' }).click();
  await expect(insp(page).getByRole('radio', { name: 'No border' })).toBeChecked();
  await expect(insp(page).getByRole('radio', { name: 'End' })).toBeChecked();
  await expect(insp(page).getByRole('switch', { name: 'Show title' })).not.toBeChecked();
  await expect(status(page)).toHaveText('All changes saved');
});

test('the look follows the widget, not the tab', async ({ page }) => {
  await openLook(page, 'Clock');
  await insp(page).getByRole('radio', { name: 'Flat' }).check({ force: true });
  await page.getByRole('region', { name: 'Widgets on this page' }).locator('.entry', { hasText: 'Metric' }).locator('.pick').click();
  await expect(insp(page).getByRole('radio', { name: 'Card' })).toBeChecked();
  await page.getByRole('region', { name: 'Widgets on this page' }).locator('.entry', { hasText: 'Clock' }).locator('.pick').click();
  await expect(insp(page).getByRole('radio', { name: 'Flat' })).toBeChecked();
});

test('stays usable as a bottom sheet at 390 px wide', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 780 });
  await openLook(page);
  const sheet = page.locator('.zone.right');
  await expect(sheet).toBeVisible();
  const box = await sheet.boundingBox();
  expect(box?.width).toBeLessThanOrEqual(390);
  const scrolls = await sheet.evaluate((el) => el.scrollHeight > el.clientHeight);
  expect(scrolls).toBe(true);
  await insp(page).getByRole('button', { name: 'Reset all looks for this widget' }).scrollIntoViewIfNeeded();
  await expect(insp(page).getByRole('button', { name: 'Reset all looks for this widget' })).toBeVisible();
  const overflow = await page.evaluate(() => document.documentElement.scrollWidth > window.innerWidth);
  expect(overflow).toBe(false);
});
