import { listen } from '@tauri-apps/api/event';
import type { AppRelease, AppUpdateProgress, BuildState, ChatEvent, FetchProgress, Presence, SyncStatus, Transfer, UiNotice, PackageEvent } from '../types';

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

export const onAppAction = (cb: (a: AppAction) => void) => subscribe<AppAction>('app-action', cb);

export type MenuAction = 'new_tab' | 'close_tab' | 'settings';
export const onMenu = (cb: (action: MenuAction) => void) => subscribe<MenuAction>('menu', cb);

export const onUiUpdate = (cb: (n: UiNotice) => void) => subscribe<UiNotice>('ui-update', cb);
export const onAppUpdate = (cb: (r: AppRelease) => void) => subscribe<AppRelease>('app-update', cb);
export const onAppUpdateProgress = (cb: (p: AppUpdateProgress) => void) => subscribe<AppUpdateProgress>('app-update-progress', cb);
export const onPackage = (cb: (e: PackageEvent) => void) => subscribe<PackageEvent>('package', cb);
export const onPackageOpen = (cb: () => void) => subscribe<null>('package-open', () => cb());
