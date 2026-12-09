// @vitest-environment jsdom
import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest';

const menuHandlers: Array<(command: string) => void> = [];
const closeAppWindow = vi.hoisted(() => vi.fn());

vi.mock('$lib/platform', () => ({
  closeAppWindow,
  onAppMenuCommand: (handler: (command: string) => void) => {
    menuHandlers.push(handler);
    return () => {
      const index = menuHandlers.indexOf(handler);
      if (index >= 0) menuHandlers.splice(index, 1);
    };
  },
}));

import { registerNotesShellShortcuts } from './registerNotesShellShortcuts';
import { tabsStore } from '$features/tabs/tabsStore.svelte';
import { registeredVerbs } from './puppet/puppetRegistry';

function press(key: string, init: Partial<KeyboardEventInit> = {}): KeyboardEvent {
  const event = new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true, ...init });
  window.dispatchEvent(event);
  return event;
}

describe('registerNotesShellShortcuts', () => {
  let stop: () => void;
  let deps: {
    openSearch: ReturnType<typeof vi.fn>;
    createNote: ReturnType<typeof vi.fn>;
    openSettings: ReturnType<typeof vi.fn>;
    toggleSidebar: ReturnType<typeof vi.fn>;
    findEnabled: ReturnType<typeof vi.fn>;
    openFind: ReturnType<typeof vi.fn>;
    stepFind: ReturnType<typeof vi.fn>;
  };

  beforeEach(() => {
    menuHandlers.length = 0;
    tabsStore.__resetForTests();
    closeAppWindow.mockClear();
    deps = {
      openSearch: vi.fn(),
      createNote: vi.fn(),
      openSettings: vi.fn(),
      toggleSidebar: vi.fn(),
      findEnabled: vi.fn(() => true),
      openFind: vi.fn(),
      stepFind: vi.fn(),
    };
    // jsdom reports a non-Mac agent, so the primary modifier is Ctrl.
    stop = registerNotesShellShortcuts(deps);
  });

  afterEach(() => {
    stop();
    vi.restoreAllMocks();
  });

  it.each([
    [',', 'openSettings'],
    ['\\', 'toggleSidebar'],
  ] as const)('runs the primary modifier + %s accelerator', (key, dep) => {
    const event = press(key, { ctrlKey: true });
    expect(deps[dep]).toHaveBeenCalledTimes(1);
    expect(event.defaultPrevented).toBe(true);
  });

  it('steps back a tab on Ctrl+Shift+Tab when WebKitGTK names the key Unidentified', () => {
    const prevTab = vi.spyOn(tabsStore, 'prevTab');
    const event = press('Unidentified', { code: 'Tab', ctrlKey: true, shiftKey: true });
    expect(prevTab).toHaveBeenCalledTimes(1);
    expect(event.defaultPrevented).toBe(true);
    prevTab.mockRestore();
  });

  it('closes the desktop window on Ctrl+Q so the close handler can flush saves', () => {
    const event = press('q', { ctrlKey: true });

    expect(closeAppWindow).toHaveBeenCalledTimes(1);
    expect(event.defaultPrevented).toBe(true);
  });

  // On macOS the application menu consumes these key equivalents before the
  // webview sees them, so the menu path is the ONLY path there — an unhandled
  // command id would make a menu item silently do nothing.
  it('runs the same commands when the native menu dispatches them', () => {
    expect(menuHandlers).toHaveLength(1);
    const dispatch = menuHandlers[0]!;

    dispatch('new-note');
    dispatch('search');
    dispatch('settings');
    dispatch('toggle-sidebar');

    expect(deps.createNote).toHaveBeenCalledTimes(1);
    expect(deps.openSearch).toHaveBeenCalledTimes(1);
    expect(deps.openSettings).toHaveBeenCalledTimes(1);
    expect(deps.toggleSidebar).toHaveBeenCalledTimes(1);
  });

  it('close-tab from the menu closes the tab, not the window', () => {
    tabsStore.newTab();
    const before = tabsStore.tabs.length;
    menuHandlers[0]!('close-tab');
    expect(tabsStore.tabs.length).toBe(before - 1);
  });

  it('claims find shortcuts without touching the editor while another surface owns input', () => {
    deps.findEnabled.mockReturnValue(false);

    expect(press('f', { ctrlKey: true }).defaultPrevented).toBe(true);
    expect(press('g', { ctrlKey: true }).defaultPrevented).toBe(true);

    expect(deps.openFind).not.toHaveBeenCalled();
    expect(deps.stepFind).not.toHaveBeenCalled();
  });

  it('the tab keys are verbs: StepTab both ways, ActivateTabByNumber counting from 1 like Cmd+N', () => {
    const run = (name: string, args: Record<string, unknown>) =>
      registeredVerbs()
        .find((verb) => verb.name === name)!
        .run(args);
    tabsStore.openNote('a', 'current');
    tabsStore.openNote('b', 'foreground');
    tabsStore.openNote('c', 'foreground');

    run('ActivateTabByNumber', { number: 1 });
    expect(tabsStore.activeTab.noteId).toBe('a');
    run('StepTab', { direction: 1 });
    expect(tabsStore.activeTab.noteId).toBe('b');
    run('StepTab', { direction: -1 });
    expect(tabsStore.activeTab.noteId).toBe('a');
    run('ActivateTabByNumber', { number: 9 });
    expect(tabsStore.activeTab.noteId).toBe('c');
    expect(run('StepTab', { direction: 2 })).toMatchObject({ status: 400 });
    expect(run('ActivateTabByNumber', { number: 0 })).toMatchObject({ status: 400 });
  });

  it.each([
    ['Linux', 'Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15', true],
    ['Windows', 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36', false],
  ])('Alt+1..9 jumps to a tab on %s only, as browsers there do', (_os, agent, switches) => {
    vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue(agent);
    tabsStore.openNote('a', 'current');
    tabsStore.openNote('b', 'foreground');
    tabsStore.openNote('c', 'foreground');

    expect(press('1', { altKey: true }).defaultPrevented).toBe(switches);
    expect(tabsStore.activeTab.noteId).toBe(switches ? 'a' : 'c');
    press('2', { ctrlKey: true });
    expect(tabsStore.activeTab.noteId).toBe('b');
    press('9', { altKey: true });
    expect(tabsStore.activeTab.noteId).toBe(switches ? 'c' : 'b');
  });

  // French AZERTY: the digit row types & é " ' ( - è _ ç unshifted, so the
  // tab chords name the key by its place, as the editor's Mod+Alt+digit do.
  // AltGr on those keys types # { [ | ` \ ^ and must reach the note.
  it('jumps to a tab by the digit key’s place on a layout whose digits need Shift', () => {
    vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue(
      'Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15',
    );
    tabsStore.openNote('a', 'current');
    tabsStore.openNote('b', 'foreground');
    tabsStore.openNote('c', 'foreground');

    expect(press('&', { code: 'Digit1', ctrlKey: true }).defaultPrevented).toBe(true);
    expect(tabsStore.activeTab.noteId).toBe('a');
    expect(press('é', { code: 'Digit2', altKey: true }).defaultPrevented).toBe(true);
    expect(tabsStore.activeTab.noteId).toBe('b');
    expect(press('ç', { code: 'Digit9', ctrlKey: true }).defaultPrevented).toBe(true);
    expect(tabsStore.activeTab.noteId).toBe('c');

    const altGr = { code: 'Digit3', modifierAltGraph: true } as Partial<KeyboardEventInit>;
    expect(press('#', { ...altGr, altKey: true }).defaultPrevented).toBe(false);
    expect(press('#', { ...altGr, ctrlKey: true, altKey: true }).defaultPrevented).toBe(false);
    expect(press('#', { ...altGr, ctrlKey: true }).defaultPrevented).toBe(false);
    expect(tabsStore.activeTab.noteId).toBe('c');

    // A US layout's Ctrl+Shift+1 names "!" on the same key: still not a tab chord.
    expect(press('!', { code: 'Digit1', ctrlKey: true, shiftKey: true }).defaultPrevented).toBe(
      false,
    );
    expect(tabsStore.activeTab.noteId).toBe('c');
  });

  it('unsubscribes from the menu on dispose', () => {
    stop();
    expect(menuHandlers).toHaveLength(0);
    stop = () => {};
  });
});
