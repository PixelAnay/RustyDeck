import { expect, test, type Page } from '@playwright/test';

// Settings page against the in-memory demo agent. The "Panel" group writes the agent's settings section;
// the "This editor" group only changes this browser.
async function openSettings(page: Page): Promise<void> {
  await page.goto('/');
  await page.getByRole('button', { name: 'Preview with demo data' }).click();
  await expect(page.getByRole('heading', { level: 1, name: 'Layout' })).toBeVisible();
  await page.goto('/#/settings');
  await expect(page.getByRole('heading', { level: 1, name: 'Settings' })).toBeVisible();
}

test('panel settings are a separate group and save to the agent', async ({ page }) => {
  await openSettings(page);
  await expect(page.getByRole('heading', { level: 2, name: 'This editor' })).toBeVisible();
  await expect(page.getByRole('heading', { level: 2, name: 'Panel' })).toBeVisible();

  await page.getByLabel('Panel theme').selectOption('paper');
  await expect(page.getByRole('region', { name: 'Panel' }).getByText('All changes saved')).toBeVisible();
  await page.getByRole('radio', { name: '12 hour' }).check();
  await page.getByRole('radio', { name: 'Fahrenheit' }).check();
  await page.getByLabel('Language').selectOption('de');
  await expect(page.getByRole('region', { name: 'Panel' }).getByText('All changes saved')).toBeVisible();

  // The demo agent lives in the page, so leave the page and come back through the app to read what it kept.
  await page.getByRole('link', { name: 'Layout' }).click();
  await page.getByRole('link', { name: 'Settings' }).click();
  await expect(page.getByLabel('Panel theme')).toHaveValue('paper');
  await expect(page.getByRole('radio', { name: '12 hour' })).toBeChecked();
  await expect(page.getByRole('radio', { name: 'Fahrenheit' })).toBeChecked();
  await expect(page.getByLabel('Language')).toHaveValue('de');
});

test('the editor theme stays local and does not touch the panel theme', async ({ page }) => {
  await openSettings(page);
  await page.getByRole('radio', { name: 'Black' }).check();
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'black');
  await expect(page.getByLabel('Panel theme')).toHaveValue('graphite');
});

for (const theme of ['graphite', 'paper'] as const) {
  for (const width of [1280, 390]) {
    test(`settings page in ${theme} at ${width} wide has no sideways scroll`, async ({ page }) => {
      await page.setViewportSize({ width, height: width === 390 ? 844 : 900 });
      await openSettings(page);
      await page.getByRole('radio', { name: theme === 'graphite' ? 'Graphite' : 'Paper' }).check();
      await expect(page.getByLabel('Panel theme')).toBeVisible();
      const overflow = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
      expect(overflow).toBeLessThanOrEqual(0);
      await page.screenshot({ path: `test-results/settings-${theme}-${width}.png`, fullPage: true });
    });
  }
}
