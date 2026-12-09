// First, so a dev build forwards the console before any other module evaluates.
import '$lib/platform/installDevConsoleForwarding';
import { mount } from 'svelte';
import { installPuppetInspector } from '$app/puppet/installPuppetInspector';
import { installGlobalHandlers } from '$features/system/crashHandler';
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

export default app;
