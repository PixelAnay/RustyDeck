import { expect, test, type Page } from '@playwright/test';

// The Weather group of the Settings page against the in-memory demo agent (src/lib/mock-weather.ts).
// The demo agent answers the place search itself, so nothing here leaves the page.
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

const group = (page: Page) => page.getByRole('region', { name: 'Weather' });
const saved = (page: Page) => group(page).getByText('All changes saved');

test('starts off with no place and says what is sent to Open-Meteo', async ({ page }) => {
  await openSettings(page);
  const g = group(page);
  await expect(g.getByRole('heading', { level: 2, name: 'Weather' })).toBeVisible();
  await expect(g.getByRole('switch', { name: /Show weather on the panel/ })).not.toBeChecked();
  await expect(g.getByText('Off by default.')).toBeVisible();
  await expect(g.getByText(/Open-Meteo gets the latitude and longitude/)).toBeVisible();
  await expect(g.getByText('No place chosen. Weather widgets stay empty until you choose one.')).toBeVisible();
  await expect(g.getByLabel('Search for a place')).toBeVisible();
});

test('search, pick, save, toggle and clear', async ({ page }) => {
  await openSettings(page);
  const g = group(page);

  await g.getByLabel('Search for a place').fill('oslo');
  const list = g.getByRole('list', { name: 'Matching places' });
  await expect(list.getByRole('button')).toHaveCount(2);
  await expect(g.getByText('2 places found. Choose one.')).toBeVisible();
  await list.getByRole('button', { name: /Oslo.*Norway/ }).click();

  await expect(saved(page)).toBeVisible();
  await expect(g.getByTestId('wx-place-name')).toHaveText('Oslo');
  await expect(g.getByText('Latitude and longitude: 59.91, 10.75')).toBeVisible();
  await expect(g.getByRole('button', { name: 'Change place' })).toBeFocused();

  await g.getByRole('switch', { name: /Show weather on the panel/ }).check();
  await expect(saved(page)).toBeVisible();

  await reopen(page);
  await expect(g.getByRole('switch', { name: /Show weather on the panel/ })).toBeChecked();
  await expect(g.getByTestId('wx-place-name')).toHaveText('Oslo');

  await g.getByRole('button', { name: 'Clear place' }).click();
  await expect(saved(page)).toBeVisible();
  await expect(g.getByTestId('wx-place-name')).toHaveCount(0);
  // The switch stays on, and the group says the widgets still need a place.
  await expect(g.getByRole('switch', { name: /Show weather on the panel/ })).toBeChecked();
  await expect(g.getByText('Weather is on, but no place is chosen. Choose one so the widgets can show data.')).toBeVisible();

  await g.getByRole('switch', { name: /Show weather on the panel/ }).uncheck();
  await expect(saved(page)).toBeVisible();
  await reopen(page);
  await expect(g.getByRole('switch', { name: /Show weather on the panel/ })).not.toBeChecked();
  await expect(g.getByText('No place chosen. Weather widgets stay empty until you choose one.')).toBeVisible();
});

test('Change place opens the search, Cancel and Escape keep the old place', async ({ page }) => {
  await openSettings(page);
  const g = group(page);
  await g.getByLabel('Search for a place').fill('berlin');
  await g.getByRole('list', { name: 'Matching places' }).getByRole('button', { name: /Berlin.*Germany/ }).click();
  await expect(g.getByTestId('wx-place-name')).toHaveText('Berlin');

  await g.getByRole('button', { name: 'Change place' }).click();
  const q = g.getByLabel('Search for a place');
  await expect(q).toBeFocused();
  await g.getByRole('button', { name: 'Cancel' }).click();
  await expect(g.getByTestId('wx-place-name')).toHaveText('Berlin');

  await g.getByRole('button', { name: 'Change place' }).click();
  await expect(q).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(g.getByTestId('wx-place-name')).toHaveText('Berlin');

  // Choosing a different place replaces it.
  await g.getByRole('button', { name: 'Change place' }).click();
  await q.fill('lisbon');
  await g.getByRole('list', { name: 'Matching places' }).getByRole('button', { name: /Lisbon/ }).click();
  await expect(g.getByTestId('wx-place-name')).toHaveText('Lisbon');
  await expect(saved(page)).toBeVisible();
});

test('the search can be run with the keyboard alone', async ({ page }) => {
  await openSettings(page);
  const g = group(page);
  const q = g.getByLabel('Search for a place');
  await q.focus();
  await page.keyboard.type('oslo');
  await page.keyboard.press('Enter');
  await expect(g.getByRole('list', { name: 'Matching places' }).getByRole('button')).toHaveCount(2);
  await page.keyboard.press('Tab');
  await expect(g.getByRole('list', { name: 'Matching places' }).getByRole('button').first()).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(g.getByTestId('wx-place-name')).toHaveText('Oslo');
  await expect(saved(page)).toBeVisible();
});

test('search states: too short, no results and an unreachable service', async ({ page }) => {
  await openSettings(page);
  const g = group(page);
  const q = g.getByLabel('Search for a place');

  await q.fill('o');
  await expect(g.getByText('Type at least 2 characters to search.')).toBeVisible();
  await expect(g.getByRole('list', { name: 'Matching places' })).toHaveCount(0);

  await q.fill('zzzz');
  await expect(g.getByText('No place found for "zzzz". Check the spelling, or try a larger town nearby.')).toBeVisible();

  await q.fill('offline');
  const alert = g.getByRole('alert');
  await expect(alert).toContainText('Open-Meteo could not be reached. Check the internet connection of this computer, then search again.');
  await q.fill('lisbon');
  await expect(g.getByRole('alert')).toHaveCount(0);
  await expect(g.getByRole('list', { name: 'Matching places' }).getByRole('button')).toHaveCount(1);
});

test('the Weather widget in the library names where to set it up', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'Preview with demo data' }).click();
  await page.goto('/#/widgets');
  await expect(page.getByRole('heading', { level: 1, name: 'Widgets' })).toBeVisible();
  await expect(page.getByText(/Settings, Weather/).first()).toBeAttached();
});

for (const theme of ['graphite', 'paper'] as const) {
  for (const width of [1280, 390]) {
    test(`weather group in ${theme} at ${width} wide has no sideways scroll`, async ({ page }) => {
      await page.setViewportSize({ width, height: width === 390 ? 844 : 900 });
      await openSettings(page);
      await page.getByRole('radio', { name: theme === 'graphite' ? 'Graphite' : 'Paper' }).check();
      const g = group(page);
      await g.getByLabel('Search for a place').fill('oslo');
      await expect(g.getByRole('list', { name: 'Matching places' }).getByRole('button')).toHaveCount(2);
      await g.scrollIntoViewIfNeeded();
      const overflow = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
      expect(overflow).toBeLessThanOrEqual(0);
      await g.screenshot({ path: `test-results/weather-${theme}-${width}-search.png` });
      await g.getByRole('list', { name: 'Matching places' }).getByRole('button', { name: /Norway/ }).click();
      await g.getByRole('switch', { name: /Show weather on the panel/ }).check();
      await expect(g.getByText('All changes saved')).toBeVisible();
      await expect(g.getByRole('switch', { name: /Show weather on the panel/ })).toBeChecked();
      await page.waitForTimeout(200);
      await g.screenshot({ path: `test-results/weather-${theme}-${width}-set.png` });
    });
  }
}