<script lang="ts">
  import { untrack } from 'svelte';

  import { isTauri, noteEditorHost } from '$lib/platform';
  import { saveConfig } from '$lib/platform/tauri';
  import {
    applyExternalImportMutation,
    getAllNotes,
    onNotesRelinked,
    whenNotesReady,
  } from '$features/notes/notes.svelte';
  import { startExternalFileOpen } from '$features/notes/externalFileOpen';
  import { createNoteSession } from '$features/notes/noteSession.svelte';
  import ForYouPage from '$features/notes/ForYouPage.svelte';
  import SearchPopup from '$features/search/SearchPopup.svelte';
  import SettingsScreen from '$features/settings/SettingsScreen.svelte';
  import DrawerSidebar from '$features/sidebar/DrawerSidebar.svelte';
  import VaultUnavailableBanner from '$features/storage/VaultUnavailableBanner.svelte';
  import { vaultAvailability } from '$features/storage/vaultAvailability.svelte';
  import { license } from '$features/license/license.svelte';
  import type { SidebarView } from '$features/sidebar/components/SidebarViewSelector.svelte';
  import { clampSidebarWidth } from '$features/sidebar/sidebarWidth';
  import { createSyncManager } from '$features/sync/syncManager.svelte';
  import SyncStatusBar from '$features/sync/SyncStatusBar.svelte';
  import { currentWriteRefusal } from '$features/sync/hostedWriteRefusal.svelte';
  import { openOnUnsavedRecoveryKeyAtLaunch } from '$features/sync/hostedUnsavedRecoveryKey.svelte';
  import { tabsStore, type OpenMode } from '$features/tabs/tabsStore.svelte';
  import { keyboard } from '$features/editor/keyboard.svelte';
  import { showGlobalToast, currentToastMessage } from '$shared/notifications/toastBus.svelte';
  import { localizedText } from '$shared/localization';

  import DesktopTopBand from './components/DesktopTopBand.svelte';
  import NoteWorkspace, { type EditorApi } from './components/NoteWorkspace.svelte';
  import { createCurrentNoteActions } from './createCurrentNoteActions.svelte';
  import { createNewNote } from './createNewNote';
  import { createEditorMountReattach } from './createEditorMountReattach';
  import { createTabNoteTransition } from './createTabNoteTransition';
  import { createTabRenames } from './createTabRenames';
  import { puppetRefusal, puppetVerb, registerPuppetVerbs } from './puppet/puppetRegistry';
  import { installNotesShellTestHook } from './installNotesShellTestHook';
  import { registerNotesShellPuppet } from './registerNotesShellPuppet';
  import { registerNotesShellShortcuts } from './registerNotesShellShortcuts';
  import { reloadAfterFullReset, resetAllNotes } from './resetAllNotes';
  import { hashForNoteId, noteIdFromPath, parseNoteIdFromHash } from './router';
  import { startNativeShell } from './startNativeShell';
  import { SIDEBAR_COLLAPSED_KEY, startTabsPersistence } from './startTabsPersistence';

  const DEFAULT_SIDEBAR_WIDTH = 280;
  const SIDEBAR_VIEW_KEY = 'futo-notes:sidebarView';

  let editor: EditorApi | undefined = $state();
  let testEditorFocused: boolean | null = null;
  let testSavesHeld = false;
  let noteBody: HTMLElement | undefined = $state();
  let titleTextarea: HTMLTextAreaElement | undefined = $state();
  let sidebarCollapsed = $state(false);
  let sidebarWidth = $state(DEFAULT_SIDEBAR_WIDTH);
  let sidebarResizing = $state(false);
  let sidebarView = $state<SidebarView>(readSidebarView());
  let settingsOpen = $state(false);
  // Which section Settings should reveal on open; the ambient license label is
  // the only caller that asks for one.
  let settingsSection = $state<'license' | 'sync' | null>(null);
  // An unconfirmed recovery key found at launch: its save screen, at Sync.
  openOnUnsavedRecoveryKeyAtLaunch(() => {
    settingsSection = 'sync';
    settingsOpen = true;
  });
  let searchOpen = $state(false);
  let lastWikilinkEditor: EditorApi | undefined;
  let lastWikilinkNoteIds = '';

  const notes = $derived(getAllNotes());
  const activeNoteId = $derived(tabsStore.activeNoteId);

  function navigate(path: string): void {
    const noteId = noteIdFromPath(path);
    if (tabsStore.activeNoteId !== noteId) tabsStore.openNote(noteId, 'current');
    writeHash(noteId);
  }

  function logEditorOpenFailure(error: unknown): void {
    console.warn('The editor could not open the note:', error);
  }

  const notMounted = () => Promise.reject(new Error('the editor is not mounted'));

  const renameTabs = createTabRenames({
    attachedNoteId: () => editor?.heldNoteId() ?? null,
    loaded: (id) => tabTransition.setLoadedNoteId(id),
  });

  const session = createNoteSession({
    getEditorContent: () => editor?.getContent(),
    getEditorSavedSource: () => editor?.savedSource(),
    getEditorNoteId: () => editor?.heldNoteId() ?? null,
    // While a test holds saves the editor counts as settled: nothing more is written.
    isEditorIdle: () => testSavesHeld || (editor?.idle() ?? true),
    // The editor re-reads the note from its host.
    reloadEditorNote: () => void editor?.reload().catch(logEditorOpenFailure),
    takeOutsideEditorChange: () => void editor?.takeOutsideChange().catch(logEditorOpenFailure),
    // Logged, and still rejected: a load whose editor did not open the note fails, so the
    // tab goes back to the note it left (createTabNoteTransition).
    openEditorNote: (id, discardUnsaved) => {
      const opening = editor?.openNote(id, discardUnsaved);
      opening?.catch(logEditorOpenFailure);
      return opening;
    },
    saveEditorNote: () => (editor ? editor.save() : notMounted()),
    renameEditorNote: (title) => (editor ? editor.rename(title) : notMounted()),
    focusEditor: () => editor?.focus(),
    isEditorFocused: () => testEditorFocused ?? editor?.hasFocus() ?? false,
    isComposing: () => editor?.isComposing() ?? false,
    getNotes: getAllNotes,
    getNoteBody: () => noteBody,
    getTitleTextarea: () => titleTextarea,
    getNoteId: () => tabsStore.activeNoteId,
    setPrevNoteId: (id) => tabTransition.setLoadedNoteId(id),
    getPendingFolder: () => tabsStore.activeTab.pendingFolder ?? null,
    onNoteRenamed: (fromId, toId) => {
      // No `fromId` moves the active tab: to the note created for a new tab, or to the copy a
      // park left the draft in. The editor already holds `toId`.
      if (fromId) renameTabs(fromId, toId);
      else tabsStore.replaceTabNoteId(tabsStore.activeTabId, toId);
      // A rename landing mid-switch would otherwise stamp a note the transition
      // never loaded, and the next click on that row no-ops.
      if (tabsStore.activeNoteId === toId) tabTransition.setLoadedNoteId(toId);
    },
    onNoteDeleted: (id) => pruneLocalDeletes([id]),
    navigate,
    isVaultLocked: () => vaultAvailability.unavailable,
  });

  const sync = createSyncManager({
    session,
    showToast: showGlobalToast,
    onRename: renameTabs,
    pruneTabsForDeletedIds: (goneIds) => {
      const gone = new Set(goneIds);
      tabsStore.pruneMissingNoteIds((id) => !gone.has(id));
    },
  });
  const stopRelinks = onNotesRelinked(session.noteRelinked);

  const editorMountReattach = createEditorMountReattach<EditorApi['openNote']>({
    isEditorBound: (mountedOpenNote) => editor?.openNote === mountedOpenNote,
    sessionHoldsNote: () => session.originalId !== null,
    reattachEditor: session.reattachEditor,
  });

  function closeActiveNote(): void {
    tabsStore.openNote(null, 'current');
    session.cancelAndClear();
  }

  function pruneLocalDeletes(ids: string[]): void {
    const deleted = new Set(ids);
    tabsStore.pruneMissingNoteIds((id) => !deleted.has(id));
  }

  const noteActions = createCurrentNoteActions({
    getActiveNoteId: () => session.originalId,
    getActiveTitle: () => session.fieldTitle,
    prepareForPrint: () =>
      editor?.readyToPrint() ?? Promise.resolve({ links: [], restore: () => {} }),
    getNoteSwitches: () => session.noteSwitches,
    getPrintAttachment: () => editor?.printAttachment() ?? null,
    runWithActiveNoteLock: session.runWithSaveLock,
    showToast: showGlobalToast,
    onDeleted: (id) => pruneLocalDeletes([id]),
    onActiveNoteDeleted: closeActiveNote,
  });

  const tabTransition = createTabNoteTransition({
    loadNote: session.loadNote,
    getNoteBody: () => noteBody,
  });

  function readSidebarView(): SidebarView {
    try {
      const stored = localStorage.getItem(SIDEBAR_VIEW_KEY);
      if (stored === 'tags' || stored === 'images') return stored;
    } catch {
      // Best-effort: localStorage may be unavailable; the default is fine.
    }
    return 'notes';
  }

  function writeHash(noteId: string | null): void {
    const next = hashForNoteId(noteId);
    if (window.location.hash !== next) window.location.hash = next;
  }

  function selectSidebarView(view: SidebarView): void {
    sidebarView = view;
    try {
      localStorage.setItem(SIDEBAR_VIEW_KEY, view);
    } catch {
      // Best-effort: localStorage may be unavailable; the default is fine.
    }
  }

  function setSidebarCollapsed(collapsed: boolean): void {
    sidebarCollapsed = collapsed;
    try {
      localStorage.setItem(SIDEBAR_COLLAPSED_KEY, String(collapsed));
    } catch {
      // Best-effort: localStorage may be unavailable; the default is fine.
    }
  }

  function toggleSidebar(): void {
    setSidebarCollapsed(!sidebarCollapsed);
  }

  function resizeSidebar(width: number): void {
    sidebarWidth = clampSidebarWidth(width);
    sidebarResizing = true;
  }

  function finishSidebarResize(width: number): void {
    sidebarWidth = clampSidebarWidth(width);
    sidebarResizing = false;
    if (isTauri) {
      void saveConfig({ sidebarWidth }).catch((error) =>
        console.warn('Failed to persist sidebar width:', error),
      );
    }
  }

  function openNote(
    noteId: string,
    event?: Pick<MouseEvent, 'metaKey' | 'ctrlKey' | 'shiftKey' | 'button'>,
  ): void {
    if (noteId === '__home__') {
      tabsStore.openNote(null, 'current');
      return;
    }
    const mode: OpenMode = tabsStore.modeFromEvent(event);
    tabsStore.openNote(noteId, mode);
    if (mode !== 'background') searchOpen = false;
  }

  function handleHashChange(): void {
    if (!tabsStore.hydrated) return;
    const noteId = parseNoteIdFromHash(window.location.hash);
    if (tabsStore.activeNoteId !== noteId) tabsStore.openNote(noteId, 'current');
  }

  function requestedNoteIdFromHash(): string | null | undefined {
    if (!window.location.hash) return undefined;
    return parseNoteIdFromHash(window.location.hash);
  }

  function handleEditorFocusChange(focused: boolean): void {
    void sync.handleEditorFocusChange(focused);
  }

  function handleEditorCompositionEnd(): void {
    void sync.handleEditorCompositionEnd();
  }

  keyboard.init();

  const stopTabsPersistence = startTabsPersistence({
    getRequestedNoteId: requestedNoteIdFromHash,
    setSidebarCollapsed,
    setSidebarWidth: (width) => {
      sidebarWidth = clampSidebarWidth(width);
    },
  });
  const stopSync = sync.start();
  // Read once, un-awaited: the license must never delay the first paint (M1).
  const stopLicense = license.start();
  const stopShortcuts = registerNotesShellShortcuts({
    openSearch: () => {
      searchOpen = true;
    },
    createNote: () => createNewNote(),
    openSettings: () => {
      settingsSection = null;
      settingsOpen = true;
    },
    toggleSidebar,
    /* Find is the OPEN NOTE's surface, and the cross-note search popup claims
     * the same chord while it is up (searchPopupShortcuts.ts). A Home tab has
     * no document, so both accelerators are no-ops there. */
    findEnabled: () => !searchOpen && Boolean(activeNoteId),
    openFind: () => editor?.openFind(),
    stepFind: (direction) => editor?.stepFind(direction),
  });
  const stopNativeShell = startNativeShell({
    enqueueFileChange: sync.enqueueFileChange,
    flushSave: session.flushSave,
    isSavePending: () => session.savePending,
  });
  const stopExternalFileOpen = startExternalFileOpen({
    whenReady: whenNotesReady,
    applyMutation: applyExternalImportMutation,
    openNote: (id) => {
      if (!tabsStore.hydrated) writeHash(id);
      else openNote(id);
    },
  });

  window.addEventListener('hashchange', handleHashChange);

  const removeTestHook = installNotesShellTestHook({
    handleSyncComplete: sync.handleSyncComplete,
    handleLiveState: sync.handleLiveState,
    handleFileChange: sync.handleFileChange,
    seedOpenNote: session.seedOpenNote,
    flushSave: session.flushSave,
    getEditor: () => editor ?? null,
    focusEditor: () => editor?.focus(),
    // A SYNTHETIC focus signal, and the only one two simultaneous desktop
    // windows can have: the editor's `hasFocus` consults `document.hasFocus()`,
    // so at most one of a harness's clients could ever report a focused editor. It
    // overrides what `session.editorFocused` reads and drives the real
    // `handleEditorFocusChange`, which is why installing this hook is gated.
    setEditorFocused: async (focused) => {
      testEditorFocused = focused;
      await sync.handleEditorFocusChange(focused);
    },
    // Deliberately NOT the override above: a caller that reads back the flag it
    // just wrote has measured nothing. This reports the editor's REAL focus, so
    // an assertion on it can fail (tests/editor-focus-signal.spec.ts).
    isEditorFocused: () => editor?.hasFocus() ?? false,
    holdSaves: async (held) => {
      await (await noteEditorHost()).editorHoldSaves(held);
      testSavesHeld = held;
    },
    getState: () => ({
      originalId: session.originalId,
      title: session.title,
      toastMessage: currentToastMessage(),
      hash: window.location.hash,
      editorContent: editor?.getContent() ?? '',
      savePending: session.savePending,
    }),
  });

  const unregisterPuppetShell = registerNotesShellPuppet({
    session,
    sync,
    tabTransition,
    notes: () => notes,
    settingsOpen: () => settingsOpen,
    searchOpen: () => searchOpen,
  });

  // The verbs for the handlers this component owns (puppetRegistry.ts). `mode`
  // is the modifier a click would carry: current, foreground or background tab.
  const unregisterPuppetVerbs = registerPuppetVerbs(() => [
    puppetVerb(
      'OpenNote',
      { noteId: 'string', mode: 'current|foreground|background?' },
      (args) => {
        const noteId = args.noteId as string;
        const mode = (args.mode as OpenMode | undefined) ?? 'current';
        if (!notes.some((note) => note.id === noteId)) {
          return puppetRefusal(
            400,
            `no such note: ${noteId} (an id is the vault path without .md, e.g. work/standup; sidebar rows list theirs as "note")`,
          );
        }
        tabsStore.openNote(noteId, mode);
        if (mode !== 'background') searchOpen = false;
        return undefined;
      },
      { controlsMatching: '[data-note-id]' },
    ),
    puppetVerb('ToggleSidebar', {}, toggleSidebar, {
      controls: ['sidebar.expandAccessibilityLabel', 'sidebar.collapseAccessibilityLabel'],
    }),
  ]);

  $effect(() => {
    if (!tabsStore.hydrated) return;
    const tab = tabsStore.activeTab;
    const tabId = tab.id;
    const noteId = tab.noteId;
    const savedScroll = tab.state?.scroll ?? 0;
    void untrack(() => tabTransition.transition(tabId, noteId, savedScroll));
  });

  $effect(() => {
    if (!tabsStore.hydrated) return;
    writeHash(tabsStore.activeNoteId);
  });

  $effect(() => {
    if (editor) untrack(editorMountReattach.editorBound);
  });

  $effect(() => {
    const currentEditor = editor;
    const noteIds = notes
      .map((note) => note.id)
      .sort()
      .join('\n');
    if (!currentEditor) return;
    if (currentEditor === lastWikilinkEditor && noteIds === lastWikilinkNoteIds) return;
    lastWikilinkEditor = currentEditor;
    lastWikilinkNoteIds = noteIds;
    currentEditor.refreshDecorations();
  });

  $effect(() => {
    return () => {
      window.removeEventListener('hashchange', handleHashChange);
      removeTestHook();
      stopRelinks();
      unregisterPuppetShell();
      unregisterPuppetVerbs();
      stopNativeShell();
      stopExternalFileOpen();
      stopShortcuts();
      stopSync();
      stopLicense();
      stopTabsPersistence();
    };
  });
</script>

<div
  class="notes-shell desktop-layout"
  class:sidebar-collapsed={sidebarCollapsed}
  class:sidebar-resizing={sidebarResizing}
  style:--sidebar-width={`${sidebarWidth}px`}
  style:--vv-offset={`${keyboard.offsetTop}px`}
>
  {#if isTauri}
    <DesktopTopBand {sidebarCollapsed} ontoggle={toggleSidebar} {notes} />
  {/if}

  <VaultUnavailableBanner />

  <div class="desktop-body">
    <DrawerSidebar
      {notes}
      activeNoteId={session.originalId}
      view={sidebarView}
      showCollapse={!isTauri}
      showResize={isTauri}
      onselectview={selectSidebarView}
      onselectnote={openNote}
      onrunwithactivenotelock={session.runWithSaveLock}
      onnoteidsrenamed={(renames) => renames.forEach(({ from, to }) => renameTabs(from, to))}
      onnoteidsdeleted={pruneLocalDeletes}
      onactivenotedeleted={closeActiveNote}
      onnewnote={() => createNewNote()}
      onnewnoteinfolder={createNewNote}
      onhome={() => tabsStore.openNote(null, 'current')}
      onsettings={() => {
        settingsSection = null;
        settingsOpen = true;
      }}
      onopenlicense={() => {
        settingsSection = 'license';
        settingsOpen = true;
      }}
      oncollapse={toggleSidebar}
      onopensearch={() => {
        searchOpen = true;
      }}
      onresize={resizeSidebar}
      onresizeend={finishSidebarResize}
    />

    <main class="note-main">
      {#if activeNoteId === null}
        <ForYouPage {notes} onnavigate={(id) => openNote(id)} />
      {/if}

      <NoteWorkspace
        {session}
        {notes}
        actions={noteActions}
        active={activeNoteId !== null}
        onfocuschange={handleEditorFocusChange}
        oncompositionend={handleEditorCompositionEnd}
        onopenlink={openNote}
        oneditormount={editorMountReattach.editorMounted}
        bind:editorApi={editor}
        bind:noteBodyEl={noteBody}
        bind:titleEl={titleTextarea}
      />

      {#if !isTauri && sidebarCollapsed}
        <button
          class="sidebar-expand-fallback-btn"
          aria-label={localizedText('sidebar.expandAccessibilityLabel')}
          onclick={toggleSidebar}
        >
          <svg
            width="20"
            height="20"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            stroke-width="1.75"
            stroke-linecap="round"
            stroke-linejoin="round"
            aria-hidden="true"
          >
            <rect x="3" y="3" width="18" height="18" rx="2" />
            <line x1="9" y1="3" x2="9" y2="21" />
            <polyline points="13 8 16 12 13 16" />
          </svg>
        </button>
      {/if}
    </main>
  </div>
</div>

<SyncStatusBar
  statusMessage={sync.syncStatusMessage}
  indicatorVisible={sync.syncIndicatorVisible}
  offline={sync.syncOffline}
  error={sync.syncError}
  errorMessage={sync.syncErrorMessage}
  reconnecting={sync.reconnecting}
  connected={sync.live}
  onclear={sync.clearSyncError}
  syncPaused={currentWriteRefusal() === 'subscriptionRequired'}
  onopensyncpaused={() => {
    settingsSection = 'sync';
    settingsOpen = true;
  }}
/>

{#if searchOpen}
  <SearchPopup
    onclose={() => {
      searchOpen = false;
    }}
    onselect={openNote}
  />
{/if}

{#if settingsOpen}
  <SettingsScreen
    initialSection={settingsSection}
    onclose={() => {
      settingsOpen = false;
    }}
    backgroundSyncError={sync.syncError}
    backgroundSyncErrorMessage={sync.syncErrorMessage}
    syncReconnecting={sync.reconnecting}
    onsimulatesync={sync.handleSyncComplete}
    onreset={resetAllNotes}
    onfailedresetdismiss={reloadAfterFullReset}
  />
{/if}
