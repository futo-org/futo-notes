// @vitest-environment jsdom
import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest';
import { mount, unmount } from 'svelte';

// The editor is a stub that keeps the props the workspace hands it, so the test reads the
// `readonly` flag the real editor would apply to its contenteditable.
const editor = vi.hoisted(() => ({ props: null as { readonly?: boolean } | null }));
vi.mock('$features/editor/desktop/DesktopEditor.svelte', () => ({
  default: function DesktopEditorStub(_anchor: unknown, props: { readonly?: boolean }) {
    editor.props = props;
    return {};
  },
}));
vi.mock('$lib/platform', () => ({}));

const phase = vi.hoisted(() => ({ installRunning: false }));
vi.mock('$features/system/updateChecker.svelte', () => ({ updateChecker: phase }));
vi.mock('$features/storage/vaultAvailability.svelte', () => ({
  vaultAvailability: { unavailable: false },
}));

import NoteWorkspace from './NoteWorkspace.svelte';

describe('NoteWorkspace during an update install', () => {
  let target: HTMLDivElement;
  let app: ReturnType<typeof mount> | null = null;

  beforeEach(() => {
    editor.props = null;
    phase.installRunning = false;
    target = document.createElement('div');
    document.body.appendChild(target);
  });

  afterEach(() => {
    if (app) void unmount(app);
    app = null;
    target.remove();
  });

  function mountWorkspace(): void {
    const session = {
      fieldTitle: 'note',
      titleWarning: '',
      originalId: 'note.md',
    };
    app = mount(NoteWorkspace, {
      target,
      props: {
        session: session as never,
        notes: [],
        actions: { menuOpen: false } as never,
        active: false,
      },
    });
  }

  it('leaves the body editable when no install runs', () => {
    mountWorkspace();
    expect(editor.props?.readonly).toBe(false);
  });

  it('makes the body editor read-only while an install runs, as the title is', () => {
    phase.installRunning = true;
    mountWorkspace();
    expect(editor.props?.readonly).toBe(true);
    expect(target.querySelector<HTMLTextAreaElement>('.title-input')?.readOnly).toBe(true);
  });
});
