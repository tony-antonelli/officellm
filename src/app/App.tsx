import { lazy, Suspense, useCallback, useEffect, useRef, useState } from 'react';
import { useAccount } from '../shared/account';
import { chatApi } from '../shared/api/client';
import { useT } from '../shared/i18n';
import { onAppAction, onAppLink, onLlmsChanged, onMenu, onPackage, onPackageOpen, isProjectAction } from '../shared/api/events';
import { message } from '@tauri-apps/plugin-dialog';
import { packagesApi } from '../shared/api/client';
import { openPackage, pickPackage } from '../features/packages/openPackage';
import { openUrl } from '@tauri-apps/plugin-opener';
import { getVersion } from '@tauri-apps/api/app';
import { feedbackUrl, GUIDE_URL, REPO_URL } from '../shared/links';
import { getT } from '../shared/i18n';
import { onAppSignal, signalApp } from '../shared/appActions';
import { localProject, parseCommentLink, parseInviteLink, parseShareLink, queueFocus } from '../shared/commentLink';
import InviteDialog from '../features/sync/InviteDialog';
import ShareViewer from '../features/sync/ShareViewer';
import { syncApi } from '../shared/api/client';
import { queuePrompt } from '../shared/pendingPrompt';
import { updateSettings } from '../shared/settings';
import type { Llm } from '../shared/types';
import { OpenSettings, type SettingsPage } from '../shared/ui/SettingsContext';
import { TabActive, TabId } from '../shared/ui/TabContext';
import type { OnboardingIntent } from '../features/onboarding/Onboarding';
import Home from '../features/home/Home';
import type { TabMeta } from '../features/workspace/Workspace';
import { hideSplash } from './splash';
import TabBar, { type TabInfo } from './TabBar';
import UpdateToast from './UpdateToast';
import ActivityDock from './ActivityDock';
import { useTabs, type Tab } from './useTabs';
import { useTabSleep } from './useTabSleep';
import { useNavHistory, type Place, type Restore } from './useNavHistory';
import type { View } from '../features/workspace/view';

const Onboarding = lazy(() => import('../features/onboarding/Onboarding'));
const SettingsDialog = lazy(() => import('../features/settings/SettingsDialog'));
const Workspace = lazy(() => import('../features/workspace/Workspace'));

const PageLoading = () => <div className="page-loading" aria-busy="true"><span className="spinner" /></div>;

function Adopt({ path, onMoved, children }: { path: string; onMoved: (next: string) => void; children: React.ReactNode }) {
  const [ready, setReady] = useState<string | null>(null);
  useEffect(() => {
    let alive = true;
    packagesApi.adopt(path)
      .then((next) => { if (!alive) return; if (next !== path) onMoved(next); else setReady(path); })
      .catch(() => { if (alive) setReady(path); });
    return () => { alive = false; };
  }, [path]);
  return ready === path ? <>{children}</> : <PageLoading />;
}

const baseName = (p: string) => p.replace(/\/+$/, '').split('/').pop() || p;

function Ready() {
  useEffect(() => { hideSplash(); }, []);
  return null;
}

export default function App() {
  const tabs = useTabs();
  const [llms, setLlms] = useState<Llm[]>([]);
  const [detecting, setDetecting] = useState(true);
  const account = useAccount();
  const [intent, setIntent] = useState<OnboardingIntent>(null);
  const clearIntent = useCallback(() => setIntent(null), []);
  const finishOnboarding = (next: OnboardingIntent) => {
    const active = tabs.tabs.find((x) => x.id === tabs.active);
    if (next && active?.project) tabs.add();
    setIntent(next);
  };
  const [meta, setMeta] = useState<Record<string, TabMeta>>({});
  const [settings, setSettings] = useState<SettingsPage | null>(null);
  const [invite, setInvite] = useState<string | null>(null);
  const [shared, setShared] = useState<string | null>(null);
  const t = useT();
  const openSettings = useCallback((page?: SettingsPage) => setSettings(page ?? 'account'), []);
  const closeSettings = useCallback(() => setSettings(null), []);
  const tabsRef = useRef(tabs);
  tabsRef.current = tabs;
  const [views, setViews] = useState<Record<string, View>>({});
  const [restore, setRestore] = useState<Restore | null>(null);
  const reportView = useCallback((id: string, v: View) => setViews((all) => (all[id] === v ? all : { ...all, [id]: v })), []);
  const activeTab = tabs.tabs.find((x) => x.id === tabs.active);
  const place: Place = activeTab?.project ? { project: activeTab.project, view: views[activeTab.id] } : { project: null };
  const go = useCallback((p: Place) => {
    const tb = tabsRef.current;
    if (!p.project) { tb.goHome(); return; }
    const existing = tb.tabs.find((x) => x.project === p.project);
    if (existing) tb.select(existing.id);
    else tb.add(p.project);
    if (p.view) setRestore({ project: p.project, view: p.view, token: Date.now() });
  }, []);
  const nav = useNavHistory(place, go);
  const sleep = useTabSleep(tabs.tabs, tabs.active, meta, views);
  const navRef = useRef(nav);
  navRef.current = nav;

  const detect = useCallback(() => {
    setDetecting(true);
    chatApi.detectLlms().then(setLlms).catch(() => setLlms([])).finally(() => setDetecting(false));
  }, []);
  useEffect(detect, [detect]);
  useEffect(() => onLlmsChanged((id) => {
    const ids = ['apikey', 'ollama', 'free'].includes(id) ? ['apikey', 'ollama', 'free'] : [id];
    for (const x of ids) {
      chatApi.detectLlm(x).then((info) => setLlms((ls) => ls.map((l) => (l.id === x ? info : l)))).catch(() => {});
    }
  }), []);
  const missing = llms.some((l) => l.supported && !l.available);
  useEffect(() => {
    if (!missing) return;
    const quiet = () => { chatApi.detectLlms().then(setLlms).catch(() => {}); };
    const id = setInterval(quiet, 120_000);
    window.addEventListener('focus', quiet);
    return () => { clearInterval(id); window.removeEventListener('focus', quiet); };
  }, [missing]);
  useEffect(() => {
    const h = (e: WheelEvent) => { if (e.ctrlKey && !(e.target as HTMLElement)?.closest?.('.pdf-container')) e.preventDefault(); };
    window.addEventListener('wheel', h, { passive: false });
    return () => window.removeEventListener('wheel', h);
  }, []);

  useEffect(() => onMenu((action) => {
    const t = tabsRef.current;
    if (action === 'new_tab') t.add();
    if (action === 'close_tab') t.close(t.active);
    if (action === 'settings') setSettings('account');
    if (action === 'prev_tab') t.step(-1);
    if (action === 'next_tab') t.step(1);
    if (action === 'new_project') {
      if (t.tabs.find((x) => x.id === t.active)?.project) t.add();
      setIntent('new');
    }
    if (action === 'open_file') {
      void pickPackage(getT()).then((p) => {
        if (!p) return;
        const tb = tabsRef.current;
        const existing = tb.tabs.find((x) => x.project === p);
        if (existing) tb.select(existing.id); else tb.add(p);
      }).catch((e) => void message(String(e), { title: 'OfficeLLM', kind: 'error' }));
    }
    if (action === 'toggle_theme') updateSettings({ theme: document.documentElement.dataset.theme === 'dark' ? 'light' : 'dark' });
    if (action === 'help_guide') void openUrl(GUIDE_URL);
    if (action === 'help_github') void openUrl(REPO_URL);
    if (action === 'help_feedback') void getVersion().catch(() => '').then((v) => openUrl(feedbackUrl(v, navigator.platform)));
    if (isProjectAction(action)) signalApp({ type: 'menu', action });
  }), []);

  useEffect(() => {
    const drain = async () => {
      for (const source of await packagesApi.pending().catch(() => [] as string[])) {
        try {
          const path = await openPackage(source, getT());
          if (!path) continue;
          const tb = tabsRef.current;
          const existing = tb.tabs.find((x) => x.project === path);
          if (existing) tb.select(existing.id); else tb.add(path);
        } catch (e) { void message(String(e), { title: 'OfficeLLM', kind: 'error' }); }
      }
    };
    void drain();
    const offOpen = onPackageOpen(() => void drain());
    const offSave = onPackage((e) => {
      const p = getT().packages;
      if (e.state === 'conflict') void message(e.message, { title: p.conflictTitle, kind: 'warning' });
      if (e.state === 'error') void message(e.message, { title: p.errorTitle, kind: 'error' });
    });
    return () => { offOpen(); offSave(); };
  }, []);

  useEffect(() => {
    const open = async (project: string, comment: string) => {
      const path = await localProject(project).catch(() => null);
      if (!path) { void message(getT().notify.notLocal, { title: 'OfficeLLM', kind: 'info' }); return; }
      const tb = tabsRef.current;
      if (comment) queueFocus(path, comment);
      const existing = tb.tabs.find((x) => x.project === path);
      if (existing) tb.select(existing.id); else tb.add(path);
      if (comment) signalApp({ type: 'focusComment', path, comment });
    };
    const drain = async () => {
      for (const url of await syncApi.pendingLinks().catch(() => [] as string[])) {
        const invite = parseInviteLink(url);
        if (invite) { setInvite(invite); continue; }
        const share = parseShareLink(url);
        if (share) { setShared(share); continue; }
        const l = parseCommentLink(url);
        if (l) await open(l.project, l.comment);
      }
    };
    void drain();
    const offLink = onAppLink(() => void drain());
    const offSignal = onAppSignal((a) => { if (a.type === 'link') void open(a.project, a.comment); });
    return () => { offLink(); offSignal(); };
  }, []);

  useEffect(() => onAppAction((a) => {
    const tb = tabsRef.current;
    if (a.type === 'open') {
      if (a.prompt) queuePrompt(a.path, a.prompt);
      const existing = tb.tabs.find((x) => x.project === a.path);
      if (existing) tb.select(existing.id);
      else tb.add(a.path);
    }
    if (a.type === 'closed') tb.tabs.filter((x) => x.project === a.path).forEach((x) => tb.close(x.id));
    if (a.type === 'settings') updateSettings(a.patch);
    signalApp(a);
  }), []);

  useEffect(() => {
    const mouse = (e: MouseEvent) => {
      if (e.button === 3) { e.preventDefault(); navRef.current.back(); }
      if (e.button === 4) { e.preventDefault(); navRef.current.forward(); }
    };
    window.addEventListener('mouseup', mouse);
    return () => window.removeEventListener('mouseup', mouse);
  }, []);

  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      const t = tabsRef.current;
      const typing = (e.target as HTMLElement)?.closest?.('input, textarea, [contenteditable="true"], .cm-editor');
      if (e.metaKey && !e.shiftKey && !e.altKey && !e.ctrlKey && !typing && (e.key === '[' || e.key === ']')) {
        e.preventDefault();
        if (e.key === '[') navRef.current.back(); else navRef.current.forward();
        return;
      }
      if (e.ctrlKey && e.key === 'Tab') { e.preventDefault(); t.step(e.shiftKey ? -1 : 1); return; }
      if (!e.metaKey || e.ctrlKey || e.altKey) return;
      if (e.key === ',') { e.preventDefault(); setSettings((p) => p ?? 'account'); return; }
      if (/^[1-9]$/.test(e.key)) { e.preventDefault(); t.nth(Number(e.key)); return; }
      if (e.shiftKey && (e.key === '[' || e.key === '{')) { e.preventDefault(); t.step(-1); }
      if (e.shiftKey && (e.key === ']' || e.key === '}')) { e.preventDefault(); t.step(1); }
    };
    window.addEventListener('keydown', key);
    return () => window.removeEventListener('keydown', key);
  }, []);

  useEffect(() => {
    const open = new Set(tabs.tabs.map((t) => t.id));
    setMeta((m) => (Object.keys(m).every((id) => open.has(id)) ? m : Object.fromEntries(Object.entries(m).filter(([id]) => open.has(id)))));
  }, [tabs.tabs]);

  const reportMeta = useCallback((id: string, m: TabMeta) => setMeta((all) => (
    all[id]?.title === m.title && all[id]?.busy === m.busy ? all : { ...all, [id]: m }
  )), []);

  const info = (tab: Tab): TabInfo => (tab.project
    ? { title: meta[tab.id]?.title || baseName(tab.project), busy: meta[tab.id]?.busy || '' }
    : { title: t.tabs.home, busy: '' });

  const current = tabs.tabs.find((x) => x.id === tabs.active);
  const currentTitle = current ? info(current).title : '';
  useEffect(() => { document.title = currentTitle ? `${currentTitle} · OfficeLLM` : 'OfficeLLM'; }, [currentTitle]);

  if (!account.loaded) return <div className="frame" />;
  if (!account.onboarded) {
    return (
      <div className="frame">
        <Suspense fallback={null}>
          <Ready />
          <Onboarding llms={llms} detecting={detecting} onRedetect={detect} onFinish={finishOnboarding} />
        </Suspense>
      </div>
    );
  }

  return (
    <OpenSettings.Provider value={openSettings}>
    <div className="frame">
      <TabBar
        tabs={tabs.tabs} active={tabs.active} info={info}
        onSelect={tabs.select} onClose={tabs.close} onAdd={() => tabs.add()} onMove={tabs.move} nav={nav}
      />
      {tabs.tabs.map((t) => {
        const on = t.id === tabs.active;
        if (t.project && !sleep.live.has(t.id)) return <div key={t.id} className="frame-page" hidden />;
        const moved = restore?.project === t.project ? restore : null;
        const wake = sleep.wake(t.id);
        const back = wake && (!moved || wake.token > moved.token) ? wake : moved;
        return (
          <div key={t.id} className="frame-page" hidden={!on}>
            <TabId.Provider value={t.id}>
            <TabActive.Provider value={on}>
              {t.project
                ? (
                  <Suspense fallback={<PageLoading />}>
                    {on && <Ready />}
                    <Adopt path={t.project} onMoved={(p) => tabs.openProject(t.id, p)}>
                      <Workspace
                        key={t.project} path={t.project} llms={llms} onHome={tabs.goHome} onMeta={(m) => reportMeta(t.id, m)}
                        onView={(v) => reportView(t.id, v)} restore={back} onOpenProject={(p) => tabs.openProject(t.id, p)}
                      />
                    </Adopt>
                  </Suspense>
                )
                : <>{on && <Ready />}<Home llms={llms} onOpen={(p) => tabs.openProject(t.id, p)} intent={on ? intent : null} onIntentDone={clearIntent} /></>}
            </TabActive.Provider>
            </TabId.Provider>
          </div>
        );
      })}
      <UpdateToast />
      {invite && (
        <InviteDialog
          token={invite} onClose={() => setInvite(null)}
          onOpen={(path) => { const tb = tabsRef.current; const existing = tb.tabs.find((x) => x.project === path); if (existing) tb.select(existing.id); else tb.add(path); }}
        />
      )}
      {shared && (
        <ShareViewer
          token={shared} onClose={() => setShared(null)}
          onOpen={(path) => { const tb = tabsRef.current; const existing = tb.tabs.find((x) => x.project === path); if (existing) tb.select(existing.id); else tb.add(path); }}
        />
      )}
      <ActivityDock />
      {settings && (
        <Suspense fallback={null}>
          <SettingsDialog llms={llms} detecting={detecting} onRedetect={detect} page={settings} onPage={setSettings} onClose={closeSettings} />
        </Suspense>
      )}
    </div>
    </OpenSettings.Provider>
  );
}
