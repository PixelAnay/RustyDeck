import { describe, expect, it } from 'vitest';
import { ApiClient } from './api';
import { EditorState, SECTION } from './editor.svelte';
import { createMockAgent } from './mock';
import { serializeLayout } from './layout';
import type { KeyValueStorage } from './versions';

function memory(): KeyValueStorage {
  const data = new Map<string, string>();
  return { getItem: (k) => data.get(k) ?? null, setItem: (k, v) => void data.set(k, v) };
}

async function open() {
  const agent = createMockAgent();
  const api = new ApiClient(agent.fetch);
  const ed = new EditorState(api, memory(), 5);
  await ed.init();
  return { ed, api };
}
const settle = () => new Promise((r) => setTimeout(r, 40));

describe('EditorState against the demo agent', () => {
  it('loads the layout, selects the first page and starts with nothing to undo', async () => {
    const { ed } = await open();
    expect(ed.load).toBe('ready');
    expect(ed.page?.title).toBe('Home');
    expect(ed.canUndo).toBe(false);
    expect(ed.versions).toHaveLength(1);
  });

  it('adds a widget, saves it with the current revision, and undo and redo write again', async () => {
    const { ed, api } = await open();
    expect(ed.addWidgetOfType('volume')).toBe(true);
    expect(ed.selected?.type).toBe('volume');
    expect(ed.save).toBe('pending');
    await settle();
    expect(ed.save).toBe('saved');
    const saved = await api.getConfig<{ pages: Array<{ widgets: unknown[] }> }>(SECTION);
    expect(saved.data.pages[0]?.widgets).toHaveLength(3);

    ed.undo();
    await settle();
    expect((await api.getConfig<{ pages: Array<{ widgets: unknown[] }> }>(SECTION)).data.pages[0]?.widgets).toHaveLength(2);
    expect(ed.canRedo).toBe(true);
    ed.redo();
    await settle();
    expect((await api.getConfig<{ pages: Array<{ widgets: unknown[] }> }>(SECTION)).data.pages[0]?.widgets).toHaveLength(3);
  });

  it('turns a burst of arrow presses into one undo step', async () => {
    const { ed } = await open();
    ed.select('clock');
    ed.nudge(0, 1);
    ed.nudge(1, 0);
    ed.nudge(1, 0);
    expect(ed.selected?.at).toMatchObject({ x: 2, y: 1 });
    ed.undo();
    expect(ed.selected?.at).toMatchObject({ x: 0, y: 0 });
    expect(ed.canUndo).toBe(false);
  });

  it('refuses a move off the grid without adding an undo step', async () => {
    const { ed } = await open();
    ed.select('clock');
    ed.nudge(-1, 0);
    expect(ed.canUndo).toBe(false);
    expect(ed.announce).toContain('does not fit');
  });

  it('refuses to add a widget when the page has no room', async () => {
    const { ed } = await open();
    for (let i = 0; i < 12; i++) ed.addWidgetOfType('now-playing');
    expect(ed.announce).toContain('no free space');
  });

  it('deletes a page with a notice, and undo brings the page back', async () => {
    const { ed } = await open();
    ed.addPageFromTemplate('media', 'Media');
    expect(ed.doc.pages).toHaveLength(2);
    ed.removePage(ed.pageId as string);
    expect(ed.doc.pages.map((p) => p.id)).toEqual(['home']);
    expect(ed.pageId).toBe('home');
    expect(ed.notice?.undo).toBe(true);
    ed.undoFromNotice();
    expect(ed.doc.pages).toHaveLength(2);
    expect(ed.notice).toBeNull();
  });

  it('validates an option, keeps the old value on error, and merges typing into one step', async () => {
    const { ed } = await open();
    ed.select('metric');
    const warn = ed.selected && (await import('./catalog')).manifestOf('metric')?.options.find((o) => o.key === 'warnAt');
    if (!warn) throw new Error('missing schema');
    ed.setOption(warn, '-1');
    expect(ed.fieldErrors.warnAt).toContain('at least');
    expect(ed.canUndo).toBe(false);
    ed.setOption(warn, '8');
    ed.setOption(warn, '80');
    expect(ed.selected?.options.warnAt).toBe(80);
    expect(ed.fieldErrors.warnAt).toBeUndefined();
    ed.undo();
    expect(ed.selected?.options.warnAt).toBeUndefined();
  });

  it('restores an older version as one undoable change', async () => {
    const { ed } = await open();
    const original = ed.versions[0];
    if (!original) throw new Error('no baseline version');
    ed.rename('home', 'Renamed');
    await settle();
    ed.restore(original);
    expect(ed.page?.title).toBe('Home');
    ed.undo();
    expect(ed.page?.title).toBe('Renamed');
  });

  it('previews only the selected page, with hidden pages shown', async () => {
    const { ed } = await open();
    ed.addPageFromTemplate('blank', 'Second');
    ed.setHidden('second', true);
    const preview = ed.previewLayout();
    const pages = preview.pages as Array<{ id: string; hidden?: unknown }>;
    expect(pages.map((p) => p.id)).toEqual(['second']);
    expect(pages[0]?.hidden).toBeUndefined();
    ed.selectPage('home');
    expect((ed.previewLayout().pages as unknown[]).length).toBe(1);
  });

  it('sends preview updates to the registered sink on every change', async () => {
    const { ed } = await open();
    const seen: number[] = [];
    ed.onPreview = (l) => seen.push((l.pages as Array<{ widgets: unknown[] }>)[0]?.widgets.length ?? -1);
    ed.addWidgetOfType('clock');
    ed.undo();
    expect(seen).toEqual([3, 2]);
  });
});

describe('conflicts through the real client', () => {
  it('offers both choices when someone else saved first, and keep-mine overwrites', async () => {
    const agent = createMockAgent();
    const api = new ApiClient(agent.fetch);
    const other = new ApiClient(agent.fetch);
    const ed = new EditorState(api, memory(), 5);
    await ed.init();

    const theirs = await other.getConfig<Record<string, unknown>>(SECTION);
    await other.putConfig(SECTION, { ...theirs.data, pages: [{ id: 'x', title: 'Theirs', widgets: [] }] }, theirs.revision);

    ed.addWidgetOfType('volume');
    await settle();
    expect(ed.save).toBe('conflict');
    expect(ed.theirs?.pages[0]?.title).toBe('Theirs');

    await ed.keepMine();
    expect(ed.save).toBe('saved');
    const now = await api.getConfig<{ pages: Array<{ title: string }> }>(SECTION);
    expect(now.data.pages[0]?.title).toBe('Home');
  });

  it('use-theirs loads the agent copy without writing it back', async () => {
    const agent = createMockAgent();
    const api = new ApiClient(agent.fetch);
    const other = new ApiClient(agent.fetch);
    const ed = new EditorState(api, memory(), 5);
    await ed.init();
    const theirs = await other.getConfig<Record<string, unknown>>(SECTION);
    const written = await other.putConfig(SECTION, { ...theirs.data, pages: [{ id: 'x', title: 'Theirs', widgets: [] }] }, theirs.revision);

    ed.addWidgetOfType('volume');
    await settle();
    ed.useTheirs();
    expect(ed.save).toBe('saved');
    expect(ed.page?.title).toBe('Theirs');
    await settle();
    expect((await api.getConfig(SECTION)).revision).toBe(written.revision);
    expect(JSON.stringify(serializeLayout(ed.doc))).toContain('Theirs');
  });
});
