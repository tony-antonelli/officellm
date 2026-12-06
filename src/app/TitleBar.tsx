import { useEffect, useRef, useState } from 'react';
import { emit } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { useT, type Dict } from '../shared/i18n';
import type { MenuAction } from '../shared/api/events';

export const IS_WINDOWS = /windows/i.test(navigator.userAgent);

type Entry = { id: MenuAction; label: (m: Dict['titlebar']) => string; keys?: string } | 'sep';
type Group = { label: (m: Dict['titlebar']) => string; entries: Entry[] };

const GROUPS: Group[] = [
  {
    label: (m) => m.file,
    entries: [
      { id: 'new_tab', label: (m) => m.newTab, keys: 'Ctrl+T' },
      { id: 'new_project', label: (m) => m.newProject, keys: 'Ctrl+N' },
      { id: 'open_file', label: (m) => m.openFile, keys: 'Ctrl+O' },
      'sep',
      { id: 'save_as', label: (m) => m.saveAs, keys: 'Ctrl+Shift+S' },
      { id: 'export', label: (m) => m.export, keys: 'Ctrl+E' },
      { id: 'build', label: (m) => m.build, keys: 'Ctrl+B' },
      'sep',
      { id: 'fork', label: (m) => m.fork },
      { id: 'reveal', label: (m) => m.reveal, keys: 'Ctrl+Alt+R' },
      'sep',
      { id: 'close_tab', label: (m) => m.closeTab, keys: 'Ctrl+W' },
    ],
  },
  {
    label: (m) => m.edit,
    entries: [{ id: 'search', label: (m) => m.search, keys: 'Ctrl+K' }],
  },
  {
    label: (m) => m.view,
    entries: [
      { id: 'view_chat', label: (m) => m.viewChat },
      { id: 'view_source', label: (m) => m.viewSource },
      { id: 'view_truth', label: (m) => m.viewTruth },
      { id: 'view_resources', label: (m) => m.viewResources },
      { id: 'view_history', label: (m) => m.viewHistory },
      { id: 'view_skills', label: (m) => m.viewSkills },
      { id: 'view_plugins', label: (m) => m.viewPlugins },
      'sep',
      { id: 'toggle_panel', label: (m) => m.togglePanel, keys: 'Ctrl+\\' },
      { id: 'present', label: (m) => m.present },
      { id: 'toggle_theme', label: (m) => m.toggleTheme },
      'sep',
      { id: 'prev_tab', label: (m) => m.prevTab, keys: 'Ctrl+Shift+[' },
      { id: 'next_tab', label: (m) => m.nextTab, keys: 'Ctrl+Shift+]' },
    ],
  },
  {
    label: (m) => m.help,
    entries: [
      { id: 'help_guide', label: (m) => m.guide },
      { id: 'help_github', label: (m) => m.github },
      'sep',
      { id: 'help_feedback', label: (m) => m.feedback },
    ],
  },
];

export function WinMenu() {
  const m = useT().titlebar;
  const [open, setOpen] = useState(false);
  const [group, setGroup] = useState(0);
  const box = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const down = (e: MouseEvent) => { if (!box.current?.contains(e.target as Node)) setOpen(false); };
    const key = (e: KeyboardEvent) => { if (e.key === 'Escape') setOpen(false); };
    const blur = () => setOpen(false);
    window.addEventListener('mousedown', down);
    window.addEventListener('keydown', key);
    window.addEventListener('blur', blur);
    return () => { window.removeEventListener('mousedown', down); window.removeEventListener('keydown', key); window.removeEventListener('blur', blur); };
  }, [open]);

  const run = (id: MenuAction) => { setOpen(false); void emit('menu', id); };
  const settings = () => { setOpen(false); void emit('menu', 'settings'); };

  return (
    <div className="win-menu" ref={box}>
      <button
        className={`win-menu-btn ${open ? 'on' : ''}`} title={m.menu} aria-label={m.menu}
        aria-haspopup="menu" aria-expanded={open}
        onClick={() => { setGroup(0); setOpen((v) => !v); }}
      >
        <svg width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.4" strokeLinecap="round"><path d="M2.5 4h11M2.5 8h11M2.5 12h11" /></svg>
      </button>
      {open && (
        <div className="win-menu-pop" role="menu">
          {GROUPS.map((g, i) => (
            <div key={i} className="win-menu-group" onMouseEnter={() => setGroup(i)}>
              <button type="button" role="menuitem" aria-haspopup="menu" aria-expanded={group === i} className={group === i ? 'on' : ''} onClick={() => setGroup(i)}>
                <span className="win-menu-label">{g.label(m)}</span>
                <svg width="10" height="10" viewBox="0 0 10 10" fill="none" stroke="currentColor" strokeWidth="1.3" strokeLinecap="round" strokeLinejoin="round"><path d="m3.5 2 3 3-3 3" /></svg>
              </button>
              {group === i && (
                <div className="win-menu-sub" role="menu">
                  {g.entries.map((e, j) => e === 'sep'
                    ? <div key={j} className="win-menu-sep" />
                    : (
                      <button key={e.id} type="button" role="menuitem" onClick={() => run(e.id)}>
                        <span className="win-menu-label">{e.label(m)}</span>
                        {e.keys && <span className="win-menu-keys">{e.keys}</span>}
                      </button>
                    ))}
                </div>
              )}
            </div>
          ))}
          <div className="win-menu-sep" />
          <button type="button" role="menuitem" onClick={settings} onMouseEnter={() => setGroup(-1)}>
            <span className="win-menu-label">{m.settings}</span>
            <span className="win-menu-keys">Ctrl+,</span>
          </button>
        </div>
      )}
    </div>
  );
}

export function WinCaption() {
  const m = useT().titlebar;
  const [max, setMax] = useState(false);

  useEffect(() => {
    const w = getCurrentWindow();
    const sync = () => { void w.isMaximized().then(setMax).catch(() => {}); };
    sync();
    const un = w.onResized(sync);
    return () => { void un.then((f) => f()); };
  }, []);

  const w = getCurrentWindow();
  return (
    <div className="win-caption">
      <button className="win-cap" title={m.minimize} aria-label={m.minimize} onClick={() => void w.minimize()}>
        <svg width="10" height="10" viewBox="0 0 10 10"><path d="M0 5.5h10" stroke="currentColor" strokeWidth="1" /></svg>
      </button>
      <button className="win-cap" title={max ? m.restore : m.maximize} aria-label={max ? m.restore : m.maximize} onClick={() => void w.toggleMaximize()}>
        {max
          ? <svg width="10" height="10" viewBox="0 0 10 10" fill="none" stroke="currentColor" strokeWidth="1"><path d="M2.5 2.5V.5h7v7h-2" /><rect x=".5" y="2.5" width="7" height="7" /></svg>
          : <svg width="10" height="10" viewBox="0 0 10 10" fill="none" stroke="currentColor" strokeWidth="1"><rect x=".5" y=".5" width="9" height="9" /></svg>}
      </button>
      <button className="win-cap close" title={m.close} aria-label={m.close} onClick={() => void w.close()}>
        <svg width="10" height="10" viewBox="0 0 10 10"><path d="m.5.5 9 9M9.5.5l-9 9" stroke="currentColor" strokeWidth="1" /></svg>
      </button>
    </div>
  );
}
