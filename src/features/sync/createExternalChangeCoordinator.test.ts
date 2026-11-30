// @vitest-environment jsdom

import { beforeEach, describe, expect, it, vi } from 'vitest';
import {
  controlledPromise,
  makeCoordinator,
  makeSession,
  noteMocks,
  resetCoordinatorMocks,
  syncMocks,
  type SessionState,
} from './__test__/coordinatorHarness';
import type { OpenNoteDispositionOutput } from './syncContract.generated';

beforeEach(resetCoordinatorMocks);

describe('engine-owned open-note disposition', () => {
  it.each([
    [{ editorFocused: true, composing: false }, false],
    [{ editorFocused: true, composing: true }, true],
  ])(
    'sends one complete editor snapshot, %o counting as focused only while composing, and no frontend disk value',
    async (focus, editorFocused) => {
      const bundle = makeCoordinator(
        makeSession({ editorContent: 'draft', savedContent: 'base', ...focus }),
      );

      await bundle.coordinator.reconcileOpenNote('active', {
        editedDuringCycle: true,
        renamedTo: 'renamed',
      });

      expect(syncMocks.classifyOpenNote).toHaveBeenCalledExactlyOnceWith({
        id: 'active',
        base: 'base',
        draft: 'draft',
        renamedTo: 'renamed',
        editorFocused,
        editedDuringCycle: true,
      });
      bundle.coordinator.stop();
    },
  );

  it.each([
    [{ kind: 'leave' } as const, 'leave'],
    [{ kind: 'adopt', content: 'peer' } as const, 'adopt'],
    [{ kind: 'deferAdopt' } as const, 'deferAdopt'],
    [{ kind: 'followRename', toId: 'renamed' } as const, 'followRename'],
    [{ kind: 'keepDraft', base: 'peer', reason: 'diverged' } as const, 'keepDraft'],
    [{ kind: 'close' } as const, 'close'],
  ])('applies the %s verdict through the one executor', async (disposition, kind) => {
    syncMocks.classifyOpenNote.mockResolvedValueOnce(disposition);
    const bundle = makeCoordinator();

    const result = await bundle.coordinator.reconcileOpenNote('active');

    expect(result.disposition).toBe(kind);
    if (kind === 'adopt') {
      expect(bundle.applyExternalContent).toHaveBeenCalledExactlyOnceWith('peer');
    } else if (kind === 'followRename') {
      // The store moved the editor's attachment; the session follows the editor, never
      // the verdict. The caller goes on to `toId`.
      expect(result.followedRenameTo).toBe('renamed');
      expect(bundle.state.originalId).toBe('active');
    } else if (kind === 'keepDraft') {
      // The editor host's next save works against its own baseline (#89).
      expect(bundle.session.resumeDraftPersistence).toHaveBeenCalledOnce();
      expect(bundle.state.savedContent).toBe('base');
    } else if (kind === 'close') {
      expect(bundle.cancelAndClear).toHaveBeenCalledOnce();
    }
    bundle.coordinator.stop();
  });

  it('uses one desktop wording for a peer-deleted draft and resumes its save', async () => {
    syncMocks.classifyOpenNote.mockResolvedValueOnce({
      kind: 'keepDraft',
      base: 'base',
      reason: 'peerDeleted',
    });
    const bundle = makeCoordinator(makeSession({ editorContent: 'draft' }));

    const result = await bundle.coordinator.reconcileOpenNote('active');

    expect(result.keptDraftId).toBe('active');
    expect(bundle.session.resumeDraftPersistence).toHaveBeenCalledOnce();
    expect(bundle.showToast).toHaveBeenCalledExactlyOnceWith({
      path: 'notes.save.openNoteDeletedKeepingDraft',
    });
    bundle.coordinator.stop();
  });

  it('defers a composing adopt and reclassifies on composition end', async () => {
    syncMocks.classifyOpenNote
      .mockResolvedValueOnce({ kind: 'deferAdopt' })
      .mockResolvedValueOnce({ kind: 'adopt', content: 'latest' });
    const bundle = makeCoordinator(makeSession({ editorFocused: true, composing: true }));

    await bundle.coordinator.reconcileOpenNote('active');
    expect(bundle.applyExternalContent).not.toHaveBeenCalled();

    bundle.state.composing = false;
    await bundle.coordinator.handleCompositionEnd();

    expect(syncMocks.classifyOpenNote).toHaveBeenCalledTimes(2);
    expect(bundle.applyExternalContent).toHaveBeenCalledExactlyOnceWith('latest');
    bundle.coordinator.stop();
  });

  it('never adopts over work typed after the deferral, and re-gathers when it settles', async () => {
    // The failure this guards: a deferral that remembers CONTENT instead of
    // intent. The peer's bytes are captured while the editor is clean, the user
    // then types, and blur applies the remembered adopt over the new draft.
    // Nothing may reach the buffer until the draft is settled, and the pass
    // that finally settles must classify the draft as it is THEN.
    syncMocks.classifyOpenNote
      .mockResolvedValueOnce({ kind: 'deferAdopt' })
      .mockResolvedValueOnce({ kind: 'leave' });
    const bundle = makeCoordinator(makeSession({ editorFocused: true }));

    await bundle.coordinator.reconcileOpenNote('active');
    expect(bundle.applyExternalContent).not.toHaveBeenCalled();

    // The user types before blurring: the draft is dirty and its save has not
    // landed, so the deferral has to wait rather than resolve against it.
    bundle.state.editorContent = 'base typed';
    bundle.state.editVersion += 1;
    bundle.state.dirty = true;
    bundle.state.editorFocused = false;
    await bundle.coordinator.handleEditorFocusChange(false);

    expect(syncMocks.classifyOpenNote).toHaveBeenCalledOnce();
    expect(bundle.applyExternalContent).not.toHaveBeenCalled();

    // The engine persists or parks that draft (here: persisted), and the next
    // edge settles the retained deferral against the draft as it is now.
    bundle.state.dirty = false;
    bundle.state.savedContent = 'base typed';
    await bundle.coordinator.handleEditorFocusChange(false);

    expect(syncMocks.classifyOpenNote).toHaveBeenLastCalledWith(
      expect.objectContaining({ id: 'active', base: 'base typed', draft: 'base typed' }),
    );
    expect(bundle.applyExternalContent).not.toHaveBeenCalled();
    bundle.coordinator.stop();
  });
});

describe('single stale-snapshot revalidation', () => {
  it.each([
    ['identity', (state: SessionState) => (state.originalId = 'other')],
    ['edit version', (state: SessionState) => (state.editVersion += 1)],
    ['draft', (state: SessionState) => (state.editorContent = 'new edit')],
    ['title', (state: SessionState) => (state.title = 'new title')],
    ['marked text', (state: SessionState) => (state.composing = true)],
  ])('does not apply an adopt after the %s changes during classification', async (_, mutate) => {
    const verdict = controlledPromise<OpenNoteDispositionOutput>();
    syncMocks.classifyOpenNote.mockReturnValueOnce(verdict.promise);
    const bundle = makeCoordinator();

    const reconciliation = bundle.coordinator.reconcileOpenNote('active');
    await Promise.resolve();
    mutate(bundle.state);
    verdict.resolve({ kind: 'adopt', content: 'peer' });

    await expect(reconciliation).resolves.toMatchObject({ stale: true });
    expect(bundle.applyExternalContent).not.toHaveBeenCalled();
    bundle.coordinator.stop();
  });

  it('serializes overlapping classifications so the later verdict wins', async () => {
    const first = controlledPromise<OpenNoteDispositionOutput>();
    syncMocks.classifyOpenNote
      .mockReturnValueOnce(first.promise)
      .mockResolvedValueOnce({ kind: 'adopt', content: 'later' });
    const bundle = makeCoordinator();

    const earlier = bundle.coordinator.reconcileOpenNote('active');
    const later = bundle.coordinator.reconcileOpenNote('active');
    await Promise.resolve();
    expect(syncMocks.classifyOpenNote).toHaveBeenCalledTimes(1);
    first.resolve({ kind: 'adopt', content: 'earlier' });
    await Promise.all([earlier, later]);

    expect(bundle.applyExternalContent.mock.calls).toEqual([['earlier'], ['later']]);
    bundle.coordinator.stop();
  });

  it('does not apply a verdict after the coordinator stops', async () => {
    const verdict = controlledPromise<OpenNoteDispositionOutput>();
    syncMocks.classifyOpenNote.mockReturnValueOnce(verdict.promise);
    const bundle = makeCoordinator();

    const reconciliation = bundle.coordinator.reconcileOpenNote('active');
    await Promise.resolve();
    bundle.coordinator.stop();
    verdict.resolve({ kind: 'adopt', content: 'peer' });
    await reconciliation;

    expect(bundle.applyExternalContent).not.toHaveBeenCalled();
  });

  it('retains a failed classification for the next blur', async () => {
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => {});
    syncMocks.classifyOpenNote
      .mockRejectedValueOnce(new Error('read failed'))
      .mockResolvedValueOnce({ kind: 'adopt', content: 'peer' });
    const bundle = makeCoordinator(makeSession({ editorFocused: true }));

    await bundle.coordinator.reconcileOpenNote('active');
    bundle.state.editorFocused = false;
    await bundle.coordinator.handleEditorFocusChange(false);

    expect(bundle.applyExternalContent).toHaveBeenCalledExactlyOnceWith('peer');
    warn.mockRestore();
    bundle.coordinator.stop();
  });
});

describe('save, composition, and watcher ordering', () => {
  it('settles a pending save before gathering facts', async () => {
    const save = controlledPromise<void>();
    const bundle = makeCoordinator(makeSession({ savePending: true }));
    vi.mocked(bundle.session.flushSave).mockImplementationOnce(async () => {
      await save.promise;
      bundle.state.savePending = false;
      bundle.state.savedContent = 'saved draft';
      bundle.state.editorContent = 'saved draft';
    });

    const reconciliation = bundle.coordinator.reconcileOpenNote('active');
    await Promise.resolve();
    expect(syncMocks.classifyOpenNote).not.toHaveBeenCalled();
    save.resolve();
    await reconciliation;

    expect(syncMocks.classifyOpenNote).toHaveBeenCalledWith(
      expect.objectContaining({ base: 'saved draft', draft: 'saved draft' }),
    );
    bundle.coordinator.stop();
  });

  it('defers a composing watcher change until composition ends', async () => {
    syncMocks.classifyOpenNote.mockResolvedValueOnce({ kind: 'adopt', content: 'peer' });
    const bundle = makeCoordinator(
      makeSession({ composing: true, editorFocused: true, savePending: true }),
    );

    await bundle.coordinator.handleFileChange({ type: 'change', filename: 'active.md' });
    expect(syncMocks.classifyOpenNote).not.toHaveBeenCalled();
    expect(noteMocks.handleExternalFileChange).toHaveBeenCalledWith('active.md');

    bundle.state.composing = false;
    bundle.state.editorFocused = false;
    bundle.state.savePending = false;
    await bundle.coordinator.handleCompositionEnd();

    expect(bundle.applyExternalContent).toHaveBeenCalledExactlyOnceWith('peer');
    bundle.coordinator.stop();
  });

  it('routes an external unlink through the engine instead of closing locally', async () => {
    syncMocks.classifyOpenNote.mockResolvedValueOnce({
      kind: 'keepDraft',
      base: 'base',
      reason: 'peerDeleted',
    });
    const bundle = makeCoordinator(makeSession({ editorContent: 'draft' }));

    await bundle.coordinator.handleFileChange({ type: 'unlink', filename: 'active.md' });

    expect(syncMocks.classifyOpenNote).toHaveBeenCalledOnce();
    expect(bundle.cancelAndClear).not.toHaveBeenCalled();
    expect(bundle.session.resumeDraftPersistence).toHaveBeenCalledOnce();
    bundle.coordinator.stop();
  });
});

// Crash #1845: the vault folder deleted while the app runs fails every handler.
describe('a vault that went missing mid-session', () => {
  const VAULT_GONE = "Can't find your vault folder at /gone. Please reconfigure in settings.";

  it('runs the rest of a bulk watcher batch, and its saved notice, after one handler fails', async () => {
    vi.useFakeTimers();
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => {});
    noteMocks.handleExternalFileChange.mockRejectedValueOnce(VAULT_GONE);
    const bundle = makeCoordinator();

    bundle.coordinator.watcherBatch.enqueue({ type: 'change', filename: 'active.md' });
    for (let index = 0; index < 10; index += 1) {
      bundle.coordinator.watcherBatch.enqueue({ type: 'change', filename: `bg-${index}.md` });
    }
    bundle.coordinator.watcherBatch.enqueue({
      type: 'rename',
      filename: 'renamed.md',
      from: 'active.md',
    });
    await vi.advanceTimersByTimeAsync(50);

    expect(noteMocks.handleExternalFileChange.mock.calls).toEqual([['active.md'], ['renamed.md']]);
    expect(bundle.notifySaved).toHaveBeenCalledOnce();
    expect(warn).toHaveBeenCalledWith(expect.any(String), VAULT_GONE);
    bundle.coordinator.stop();
    warn.mockRestore();
    vi.useRealTimers();
  });

  it('keeps a deferral whose save failed for the next blur', async () => {
    vi.useFakeTimers();
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => {});
    syncMocks.classifyOpenNote
      .mockResolvedValueOnce({ kind: 'deferAdopt' })
      .mockResolvedValueOnce({ kind: 'adopt', content: 'peer' });
    const bundle = makeCoordinator(makeSession({ editorFocused: true }));
    vi.mocked(bundle.session.flushSave).mockRejectedValueOnce(VAULT_GONE);

    await bundle.coordinator.reconcileOpenNote('active');
    bundle.state.editorFocused = false;
    await expect(bundle.coordinator.handleEditorFocusChange(false)).resolves.toBeUndefined();
    expect(bundle.applyExternalContent).not.toHaveBeenCalled();

    await bundle.coordinator.handleEditorFocusChange(false);
    expect(bundle.applyExternalContent).toHaveBeenCalledExactlyOnceWith('peer');
    bundle.coordinator.stop();
    warn.mockRestore();
    vi.useRealTimers();
  });

  it('asks for no auto-push when the only change in a bulk batch was one that failed', async () => {
    vi.useFakeTimers();
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => {});
    noteMocks.handleExternalFileChange.mockRejectedValueOnce(VAULT_GONE);
    const bundle = makeCoordinator();

    bundle.coordinator.watcherBatch.enqueue({ type: 'change', filename: 'active.md' });
    for (let index = 0; index < 10; index += 1) {
      bundle.coordinator.watcherBatch.enqueue({ type: 'unlink', filename: `bg-${index}.md` });
    }
    await vi.advanceTimersByTimeAsync(50);

    expect(noteMocks.handleExternalFileChange).toHaveBeenCalledWith('active.md');
    expect(bundle.notifySaved).not.toHaveBeenCalled();
    bundle.coordinator.stop();
    warn.mockRestore();
    vi.useRealTimers();
  });

  it('drops a deferral whose note was switched away from during its save', async () => {
    vi.useFakeTimers();
    syncMocks.classifyOpenNote
      .mockResolvedValueOnce({ kind: 'deferAdopt' })
      .mockResolvedValueOnce({ kind: 'adopt', content: 'peer' });
    const bundle = makeCoordinator(makeSession({ editorFocused: true }));
    vi.mocked(bundle.session.flushSave).mockImplementationOnce(async () => {
      bundle.state.originalId = 'other';
    });

    await bundle.coordinator.reconcileOpenNote('active');
    bundle.state.editorFocused = false;
    await bundle.coordinator.handleEditorFocusChange(false);

    // Back on the note: the obsolete deferral is gone, so nothing is adopted.
    bundle.state.originalId = 'active';
    await bundle.coordinator.handleEditorFocusChange(false);
    expect(syncMocks.classifyOpenNote).toHaveBeenCalledOnce();
    expect(bundle.applyExternalContent).not.toHaveBeenCalled();
    bundle.coordinator.stop();
    vi.useRealTimers();
  });

  it('leaves a deferral that arrived during its save for that deferral to settle', async () => {
    vi.useFakeTimers();
    syncMocks.classifyOpenNote
      .mockResolvedValueOnce({ kind: 'deferAdopt' })
      .mockResolvedValueOnce({ kind: 'deferAdopt' });
    const bundle = makeCoordinator(makeSession({ editorFocused: true }));
    vi.mocked(bundle.session.flushSave).mockImplementationOnce(async () => {
      await bundle.coordinator.reconcileOpenNote('active', { editedDuringCycle: true });
    });

    await bundle.coordinator.reconcileOpenNote('active');
    bundle.state.editorFocused = false;
    await bundle.coordinator.handleEditorFocusChange(false);
    expect(syncMocks.classifyOpenNote).toHaveBeenCalledTimes(2);

    await bundle.coordinator.handleEditorFocusChange(false);
    expect(syncMocks.classifyOpenNote).toHaveBeenCalledTimes(3);
    expect(syncMocks.classifyOpenNote).toHaveBeenLastCalledWith(
      expect.objectContaining({ editedDuringCycle: true }),
    );
    bundle.coordinator.stop();
    vi.useRealTimers();
  });

  it('drops a deferral whose note was switched away from during a save that failed', async () => {
    vi.useFakeTimers();
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => {});
    syncMocks.classifyOpenNote
      .mockResolvedValueOnce({ kind: 'deferAdopt' })
      .mockResolvedValueOnce({ kind: 'adopt', content: 'peer' });
    const bundle = makeCoordinator(makeSession({ editorFocused: true }));
    vi.mocked(bundle.session.flushSave).mockImplementationOnce(async () => {
      bundle.state.originalId = 'other';
      throw VAULT_GONE;
    });

    await bundle.coordinator.reconcileOpenNote('active');
    bundle.state.editorFocused = false;
    await bundle.coordinator.handleEditorFocusChange(false);

    bundle.state.originalId = 'active';
    await bundle.coordinator.handleEditorFocusChange(false);
    expect(syncMocks.classifyOpenNote).toHaveBeenCalledOnce();
    expect(bundle.applyExternalContent).not.toHaveBeenCalled();
    bundle.coordinator.stop();
    warn.mockRestore();
    vi.useRealTimers();
  });
});
