import { listen } from '@tauri-apps/api/event';
import type { AppRelease, AppUpdateProgress, BuildState, ChatEvent, FetchProgress, Presence, SyncStatus, Transfer, UiNotice, PackageEvent, RuntimeProgress, PluginProgress } from '../types';

type Unsubscribe = () => void;

function subscribe<T>(name: string, cb: (payload: T) => void): Unsubscribe {
  const un = listen<T>(name, ({ payload }) => cb(payload));
  return () => { un.then((f) => f()); };
}

export const onChatEvent = (cb: (conv: string, ev: ChatEvent) => void) =>
  subscribe<{ conv: string; ev: ChatEvent }>('chat', ({ conv, ev }) => cb(conv, ev));

export const onBuild = (cb: (state: BuildState) => void) => subscribe<BuildState>('build', cb);

export const onPresence = (cb: (p: Presence) => void) => subscribe<Presence>('presence', cb);

export const onSync = (cb: (status: SyncStatus) => void) => subscribe<SyncStatus>('sync', cb);

export const onFetch = (cb: (p: FetchProgress) => void) => subscribe<FetchProgress>('fetch', cb);

export const onTransfer = (cb: (t: Transfer) => void) => subscribe<Transfer>('transfer', cb);

import type { AppAction } from '../appActions';

export const onAppLink = (cb: () => void) => subscribe<null>('app-link', () => cb());
export const onAppAction = (cb: (a: AppAction) => void) => subscribe<AppAction>('app-action', cb);

const PROJECT = ['save_as', 'export', 'build', 'reveal', 'fork', 'view_chat', 'view_source', 'view_truth', 'view_resources', 'view_history', 'view_skills', 'view_plugins', 'toggle_panel', 'search', 'present'] as const;
export type ProjectMenuAction = typeof PROJECT[number];
export const isProjectAction = (a: string): a is ProjectMenuAction => (PROJECT as readonly string[]).includes(a);
export type MenuAction = ProjectMenuAction | 'new_tab' | 'close_tab' | 'settings' | 'new_project' | 'open_file' | 'prev_tab' | 'next_tab' | 'toggle_theme' | 'help_guide' | 'help_github' | 'help_feedback';
export const onMenu = (cb: (action: MenuAction) => void) => subscribe<MenuAction>('menu', cb);

export const onUiUpdate = (cb: (n: UiNotice) => void) => subscribe<UiNotice>('ui-update', cb);
export const onAppUpdate = (cb: (r: AppRelease) => void) => subscribe<AppRelease>('app-update', cb);
export const onAppUpdateProgress = (cb: (p: AppUpdateProgress) => void) => subscribe<AppUpdateProgress>('app-update-progress', cb);
export const onPackage = (cb: (e: PackageEvent) => void) => subscribe<PackageEvent>('package', cb);
export const onPackageOpen = (cb: () => void) => subscribe<null>('package-open', () => cb());
export const onLlmsChanged = (cb: (id: string) => void) => subscribe<string>('llms-changed', cb);
export const onRuntimeProgress = (cb: (p: RuntimeProgress) => void) => subscribe<RuntimeProgress>('runtime-progress', cb);
export const onPluginProgress = (cb: (p: PluginProgress) => void) => subscribe<PluginProgress>('plugin-progress', cb);

export type ReelsProgress = { id?: string; path?: string; stage: string; done: number; total: number };
export const onReelsExport = (cb: (p: ReelsProgress) => void) => subscribe<ReelsProgress>('reels-export-progress', cb);
export const onReelsInstall = (cb: (p: ReelsProgress) => void) => subscribe<ReelsProgress>('reels-install-progress', cb);
