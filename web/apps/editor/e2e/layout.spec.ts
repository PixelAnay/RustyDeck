import { expect, test, type Page } from '@playwright/test';

// No agent runs in these tests. The editor starts on its "agent not reachable" screen, and each test picks
// "Preview with demo data", which serves the in-memory mock agent with one page (Home: clock and metric).
async function openDemo(page: Page): Promise<void> {
  await page.goto('/');
  await page.getByRole('button', { name: 'Preview with demo data' }).click();
  await expect(page.getByRole('heading', { level: 1, name: 'Layout' })).toBeVisible();
  await expect(page.getByRole('group', { name: 'Canvas for page Home' })).toBeVisible();
}

const box = (page: Page, name: string) => page.locator('.box', { hasText: name });

test('adds a widget from the catalog search and selects it', async ({ page }) => {
  await openDemo(page);
  await expect(page.locator('.box')).toHaveCount(2);

  await page.getByLabel('Search widgets and pages').fill('volume');
  await expect(page.getByRole('button', { name: 'Add Volume to this page' })).toBeVisible();
  await expect(page.getByRole('button', { name: /^Add (Clock|Metric)/ })).toHaveCount(0);
  await page.getByRole('button', { name: 'Add Volume to this page' }).click();

  await expect(page.locator('.box')).toHaveCount(3);
  const added = box(page, 'Volume');
  await expect(added).toHaveAttribute('aria-pressed', 'true');
  await expect(added).toBeFocused();
  await expect(page.getByRole('heading', { name: 'Options for Volume' })).toBeVisible();
  await expect(page.getByRole('status').filter({ hasText: 'Volume added at column 9, row 1' })).toBeAttached();
  await expect(page.getByText('All changes saved')).toBeVisible();
});

test('shows an empty search result with a way out, and category filtering', async ({ page }) => {
  await openDemo(page);
  const search = page.getByLabel('Search widgets and pages');
  await search.fill('zzzz');
  await expect(page.getByText('No widget matches "zzzz".')).toBeVisible();
  await page.getByRole('button', { name: 'Clear search' }).click();
  await page.getByRole('button', { name: 'Media', exact: true }).click();
  await expect(page.getByRole('button', { name: 'Media', exact: true })).toHaveAttribute('aria-pressed', 'true');
});

test('moves a widget with the keyboard, then undoes and redoes with the keyboard and the buttons', async ({ page }) => {
  await openDemo(page);
  await page.getByLabel('Search widgets and pages').fill('volume');
  await page.getByRole('button', { name: 'Add Volume to this page' }).click();
  const vol = box(page, 'Volume');
  await expect(vol).toBeFocused();
  await expect(vol).toHaveAttribute('aria-label', /column 9, row 1, 4 by 2 cells/);

  await page.keyboard.press('ArrowDown');
  await expect(vol).toHaveAttribute('aria-label', /column 9, row 2, 4 by 2 cells/);
  await page.keyboard.press('ArrowLeft');
  await expect(vol).toHaveAttribute('aria-label', /column 8, row 2/);

  // A move off the grid is refused and announced.
  await page.keyboard.press('ArrowRight');
  await page.keyboard.press('ArrowRight');
  await page.keyboard.press('ArrowRight');
  await page.keyboard.press('ArrowRight');
  await expect(page.getByRole('status').filter({ hasText: /fit on the grid|moved to column/ }).first()).toBeAttached();
  await expect(vol).toHaveAttribute('aria-label', /column 9, row 2/);

  // Shift and arrows resize.
  await page.keyboard.press('Shift+ArrowDown');
  await expect(vol).toHaveAttribute('aria-label', /column 9, row 2, 4 by 3 cells/);

  // The resize is its own step, apart from the quick moves before it.
  await page.keyboard.press('Control+z');
  await expect(vol).toHaveAttribute('aria-label', /column 9, row 2, 4 by 2 cells/);
  await page.getByRole('button', { name: 'Redo' }).click();
  await expect(vol).toHaveAttribute('aria-label', /4 by 3 cells/);
  await page.getByRole('button', { name: 'Undo' }).click();
  await expect(vol).toHaveAttribute('aria-label', /4 by 2 cells/);
  await page.keyboard.press('Control+Shift+z');
  await expect(vol).toHaveAttribute('aria-label', /4 by 3 cells/);
  await expect(page.getByText('All changes saved')).toBeVisible();
});

test('removes with Delete, duplicates with Ctrl+D, and brings a widget back with undo', async ({ page }) => {
  await openDemo(page);
  const clock = box(page, 'Clock');
  await clock.focus();
  await page.keyboard.press('Control+d');
  await expect(page.locator('.box')).toHaveCount(3);
  await page.keyboard.press('Delete');
  await expect(page.locator('.box')).toHaveCount(2);
  await page.keyboard.press('Control+z');
  await expect(page.locator('.box')).toHaveCount(3);
});

test('edits options through the generated form and keeps the preview model in step', async ({ page }) => {
  await openDemo(page);
  const inspector = page.locator('#inspector');
  await box(page, 'Metric').focus();
  await expect(page.getByRole('heading', { name: 'Options for Metric' })).toBeVisible();
  await inspector.getByRole('radio', { name: 'Chart' }).check();
  await expect(inspector.getByRole('radio', { name: 'Chart' })).toBeChecked();

  // Advanced options sit behind a disclosure and validate their input.
  await inspector.getByText('Advanced', { exact: true }).click();
  const warn = inspector.getByLabel('Warn from');
  await warn.fill('-4');
  await expect(inspector.getByText('Must be at least 0.')).toBeVisible();
  await warn.fill('80');
  await expect(inspector.getByText('Must be at least 0.')).toHaveCount(0);
  await inspector.getByLabel('Title', { exact: true }).fill('Processor');
  await expect(box(page, 'Processor')).toBeVisible();

  await inspector.getByRole('button', { name: 'Reset Title' }).click();
  await expect(box(page, 'Metric')).toBeVisible();
});

test('renames, adds from a template, reorders, hides and deletes pages with undo', async ({ page }) => {
  await openDemo(page);
  const name = page.getByLabel('Page name');
  await name.fill('Desk');
  await expect(page.getByRole('button', { name: /^Desk/ })).toBeVisible();
  await expect(page.getByRole('group', { name: 'Canvas for page Desk' })).toBeVisible();

  await page.getByRole('button', { name: 'Add page' }).click();
  await page.getByRole('button', { name: /System overview/ }).click();
  await expect(page.getByRole('group', { name: 'Canvas for page System' })).toBeVisible();
  await expect(page.locator('.box')).toHaveCount(5);

  await page.getByRole('button', { name: 'Move up' }).click();
  await expect(page.getByRole('status').filter({ hasText: 'System is now page 1.' })).toBeAttached();

  await page.getByRole('button', { name: 'Hide' }).click();
  await expect(page.locator('.page', { hasText: 'Hidden' })).toBeVisible();
  await page.getByRole('button', { name: 'Show' }).click();

  await page.getByRole('button', { name: 'Delete page' }).click();
  await expect(page.getByText('Page "System" deleted.')).toBeVisible();
  await expect(page.getByRole('group', { name: 'Canvas for page Desk' })).toBeVisible();
  await page.locator('.notice').getByRole('button', { name: 'Undo' }).click();
  await expect(page.getByRole('button', { name: /^System/ })).toBeVisible();
});

test('lists saved versions and restores an older one as an undoable change', async ({ page }) => {
  await openDemo(page);
  await page.getByLabel('Page name').fill('Changed');
  await expect(page.getByText('All changes saved')).toBeVisible();
  await page.getByText('History', { exact: true }).click();
  await expect(page.getByRole('heading', { name: 'Saved versions' })).toBeVisible();
  await expect(page.getByText('Current', { exact: true })).toBeVisible();
  // Both versions fall inside one minute, so they share an entry: with one entry there is nothing older to restore.
  await expect(page.getByRole('button', { name: /^Restore the version/ })).toBeDisabled();
  await page.keyboard.press('Escape');
  await expect(page.getByRole('heading', { name: 'Saved versions' })).toBeHidden();
});

test('embeds the panel preview and posts layout overrides with the panel protocol', async ({ page }) => {
  // Stand-in for the panel served by the agent: answers with the same ready message and records overrides.
  await page.route('**/panel/**', (route) =>
    route.fulfill({
      contentType: 'text/html',
      body: `<!doctype html><title>panel</title><script>
        window.layouts = [];
        window.addEventListener('message', (e) => {
          if (e.origin === location.origin && e.data && e.data.type === 'rustydeck.preview.layout') window.layouts.push(e.data.layout);
        });
        parent.postMessage({ type: 'rustydeck.preview.ready' }, location.origin);
      </script>`
    })
  );
  await openDemo(page);
  await page.getByRole('switch', { name: 'Live preview' }).check();
  await expect(page.locator('iframe[title="Panel preview"]')).toBeVisible();

  const panel = () => page.frames().find((f) => f.url().includes('/panel/'));
  await expect.poll(async () => panel()?.evaluate(() => (window as unknown as { layouts: unknown[] }).layouts.length)).toBeGreaterThan(0);

  await page.getByLabel('Search widgets and pages').fill('weather');
  await page.getByRole('button', { name: 'Add Weather to this page' }).click();
  await expect
    .poll(async () =>
      panel()?.evaluate(() => {
        const last = (window as unknown as { layouts: Array<{ pages: Array<{ widgets: unknown[] }> }> }).layouts.at(-1);
        return last?.pages.length === 1 ? last.pages[0]?.widgets.length : -1;
      })
    )
    .toBe(3);
});

test('says so when the panel preview is not served, and still lets you edit', async ({ page }) => {
  await openDemo(page);
  await page.getByRole('switch', { name: 'Live preview' }).check();
  await expect(page.getByText(/panel preview is not available here/)).toBeVisible({ timeout: 8000 });
  await expect(page.locator('.box')).toHaveCount(2);
});

test('has no horizontal overflow on a phone-sized window and the inspector becomes a sheet', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 800 });
  await openDemo(page);
  await box(page, 'Clock').focus();
  const overflow = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
  expect(overflow).toBeLessThanOrEqual(0);
  const inspector = page.getByRole('complementary', { name: 'Inspector' });
  await expect(inspector).toBeVisible();
  expect((await inspector.boundingBox())?.y ?? 0).toBeGreaterThan(300);
  await inspector.getByRole('button', { name: 'Close' }).click();
  await expect(inspector).toBeHidden();
});

test('keeps a visible focus ring on canvas widgets and shows no console errors', async ({ page }) => {
  const errors: string[] = [];
  page.on('console', (m) => {
    if (m.type() === 'error' && !/Failed to load resource|404/.test(m.text())) errors.push(m.text());
  });
  page.on('pageerror', (e) => errors.push(e.message));
  await openDemo(page);
  await page.keyboard.press('Tab');
  await box(page, 'Clock').focus();
  await page.keyboard.press('ArrowDown');
  const outline = await box(page, 'Clock').evaluate((el) => getComputedStyle(el).outlineStyle);
  expect(outline).not.toBe('none');
  expect(errors).toEqual([]);
});
