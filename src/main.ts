// First, so a dev build forwards the console before any other module evaluates.
import '$lib/platform/installDevConsoleForwarding';
import { mount } from 'svelte';
import { installPuppetInspector } from '$app/puppet/installPuppetInspector';
import { installGlobalHandlers, reportCaughtError } from '$features/system/crashHandler';
import { rulesLoadError } from '$lib/rules';
import { prefetchLocalNoteListing } from '$lib/localNoteStore';
import { readPersistedNoteSortOrder } from '$features/notes/noteSortOrder';
import App from './App.svelte';
import './styles/app.css';
import './styles/desktop-fonts.css';

installGlobalHandlers();
installPuppetInspector();
prefetchLocalNoteListing(readPersistedNoteSortOrder());

const app = mount(App, {
  target: document.getElementById('app')!,
});
// After the mount: a rules module the webview refused must not blank the shell.
if (rulesLoadError !== null) reportCaughtError(rulesLoadError);

export default app;
