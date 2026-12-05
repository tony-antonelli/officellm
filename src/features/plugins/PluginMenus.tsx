import { useCallback, useEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { convertFileSrc } from '@tauri-apps/api/core';
import { pluginsApi } from '../../shared/api/client';
import { getT, useT } from '../../shared/i18n';
import { useSettings } from '../../shared/settings';
import { onAppSignal, signalApp } from '../../shared/appActions';
import { queuePrompt } from '../../shared/pendingPrompt';
import type { PluginCommand, PluginContributions, PluginMenu, PluginOutcome, PluginPanel } from '../../shared/types';
import { IClose, IShield } from '../../shared/ui/Icons';
import { confirmTrust } from './PluginsManager';

const EMPTY: PluginContributions = { menus: [], commands: [], panels: [], untrusted: [] };
const kept = new Map<string, PluginContributions>();

const errText = (e: unknown) => String((e as { message?: string })?.message ?? e);

type Toast = { id: number; tone: 'run' | 'ok' | 'err'; title: string; output?: string };

export function useContributions(project?: string) {
  const key = project ?? '';
  const [c, setC] = useState<PluginContributions>(kept.get(key) ?? EMPTY);
  const reload = useCallback(async () => {
    try {
      const next = await pluginsApi.contributions(project);
      kept.set(key, next);
      setC(next);
    } catch {
      setC(EMPTY);
    }
  }, [project, key]);
  useEffect(() => { setC(kept.get(key) ?? EMPTY); void reload(); }, [reload, key]);
  useEffect(() => onAppSignal((a) => {
    if (a.type === 'plugins' || a.type === 'skills' || (a.type === 'refresh' && a.path === project)) void reload();
  }), [reload, project]);
  return c;
}

const seconds = (ms: number) => (ms < 1000 ? `${ms} ms` : `${(ms / 1000).toFixed(1)} s`);

export async function runCommand(cmd: PluginCommand, project: string | undefined, report: (t: Omit<Toast, 'id'>) => void, openPanel: (id: string) => void) {
  const s = getT().plugins;
  if (cmd.when === 'project' && !project) {
    report({ tone: 'err', title: s.needProject });
    return null;
  }
  report({ tone: 'run', title: s.running(cmd.title) });
  let out: PluginOutcome;
  try {
    out = await pluginsApi.run(cmd.plugin, cmd.scope, cmd.id, project);
  } catch (e) {
    report({ tone: 'err', title: errText(e) });
    return null;
  }
  if (out.kind === 'exec') {
    const text = [out.stdout.trim(), out.stderr.trim()].filter(Boolean).join('\n');
    if (out.timedOut) report({ tone: 'err', title: s.timedOut(cmd.title), output: text });
    else if (out.code !== 0) report({ tone: 'err', title: s.failed(cmd.title, out.code), output: text });
    else report({ tone: 'ok', title: s.done(cmd.title, seconds(out.millis)), output: text || undefined });
  } else if (out.kind === 'prompt') {
    report({ tone: 'ok', title: cmd.title });
    if (project) {
      queuePrompt(project, out.text);
      signalApp({ type: 'open', path: project, prompt: out.text });
    }
  } else {
    report({ tone: 'ok', title: cmd.title });
    openPanel(out.panel);
  }
  return out;
}

function splitPath(file: string) {
  const i = Math.max(file.lastIndexOf('/'), file.lastIndexOf('\\'));
  return i > 0 ? [file.slice(0, i), file.slice(i + 1)] : [file, ''];
}

export function panelUrl(entry: string) {
  const [dir, name] = splitPath(entry);
  return `${convertFileSrc(dir)}/${encodeURIComponent(name)}`;
}

function PanelHost({ panel, commands, project, onClose, report }: {
  panel: PluginPanel; commands: PluginCommand[]; project?: string; onClose: () => void; report: (t: Omit<Toast, 'id'>) => void;
}) {
  const t = useT();
  const { lang } = useSettings();
  const frame = useRef<HTMLIFrameElement>(null);
  useEffect(() => {
    const own = commands.filter((c) => c.plugin === panel.plugin && c.scope === panel.scope);
    const reply = (msg: object) => frame.current?.contentWindow?.postMessage({ officellm: 1, ...msg }, '*');
    const onMessage = async (e: MessageEvent) => {
      if (e.source !== frame.current?.contentWindow) return;
      const m = e.data as { officellm?: number; id?: string; type?: string; command?: string; text?: string };
      if (!m || m.officellm !== 1) return;
      if (m.type === 'close') { onClose(); return; }
      if (m.type === 'prompt' && m.text && project) {
        queuePrompt(project, m.text);
        signalApp({ type: 'open', path: project, prompt: m.text });
        reply({ type: 'result', id: m.id, ok: true });
        return;
      }
      if (m.type === 'run') {
        const cmd = own.find((c) => c.id === m.command);
        if (!cmd) { reply({ type: 'result', id: m.id, ok: false, error: 'unknown_command' }); return; }
        const out = await runCommand(cmd, project, report, () => {});
        reply({ type: 'result', id: m.id, ok: !!out, result: out });
      }
    };
    window.addEventListener('message', onMessage);
    return () => window.removeEventListener('message', onMessage);
  }, [commands, panel, project, onClose, report]);

  const greet = () => frame.current?.contentWindow?.postMessage({ officellm: 1, type: 'context', project: project ?? null, lang, plugin: panel.plugin }, '*');

  return createPortal(
    <aside className="plugin-panel" role="dialog" aria-label={panel.title}>
      <header className="plugin-panel-bar">
        <span className="ellipsis">{panel.title}</span>
        <span className="plugin-panel-from">{panel.plugin}</span>
        <button className="icon-btn sm" title={t.plugins.close} onClick={onClose}><IClose size={12} /></button>
      </header>
      <iframe ref={frame} title={panel.title} sandbox="allow-scripts allow-same-origin allow-forms" src={panelUrl(panel.entry)} onLoad={greet} />
    </aside>,
    document.body,
  );
}

function Menu({ menu, commands, onRun }: { menu: PluginMenu; commands: PluginCommand[]; onRun: (c: PluginCommand) => void }) {
  const t = useT().plugins;
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    const away = (e: PointerEvent) => { if (!box.current?.contains(e.target as Node)) setOpen(false); };
    const esc = (e: KeyboardEvent) => { if (e.key === 'Escape') setOpen(false); };
    window.addEventListener('pointerdown', away);
    window.addEventListener('keydown', esc);
    return () => { window.removeEventListener('pointerdown', away); window.removeEventListener('keydown', esc); };
  }, [open]);
  const find = (id: string | null) => commands.find((c) => c.plugin === menu.plugin && c.scope === menu.scope && c.id === id);
  return (
    <div className="plugin-menu" ref={box}>
      <button className={`plugin-menu-btn ${open ? 'on' : ''}`} title={t.menuTip(menu.plugin)} aria-expanded={open} onClick={() => setOpen((x) => !x)}>
        {menu.title}
      </button>
      {open && (
        <div className="plugin-menu-pop" role="menu">
          {menu.items.map((item, i) => {
            if (item.separator) return <div key={i} className="plugin-menu-sep" role="separator" />;
            const cmd = find(item.command);
            if (!cmd) return null;
            return (
              <button key={i} role="menuitem" title={cmd.description || undefined} onClick={() => { setOpen(false); onRun(cmd); }}>
                {cmd.title}
              </button>
            );
          })}
        </div>
      )}
    </div>
  );
}

export default function PluginMenus({ project }: { project?: string }) {
  const t = useT().plugins;
  const c = useContributions(project);
  const [panel, setPanel] = useState<PluginPanel | null>(null);
  const [toast, setToast] = useState<Toast | null>(null);
  const seq = useRef(0);

  const report = useCallback((x: Omit<Toast, 'id'>) => {
    const id = ++seq.current;
    setToast({ ...x, id });
    if (x.tone === 'ok' && !x.output) setTimeout(() => setToast((cur) => (cur?.id === id ? null : cur)), 3500);
  }, []);

  useEffect(() => { setPanel(null); }, [project]);

  const run = (cmd: PluginCommand) => {
    void runCommand(cmd, project, report, (id) => {
      const p = c.panels.find((x) => x.plugin === cmd.plugin && x.scope === cmd.scope && x.id === id);
      if (p) setPanel(p);
    });
  };

  const trustAll = async () => {
    for (const p of c.untrusted) {
      try {
        if (!(await confirmTrust(p, project))) break;
      } catch (e) {
        report({ tone: 'err', title: `${p.title}: ${errText(e)}` });
        break;
      }
    }
  };

  if (!c.menus.length && !c.untrusted.length && !toast && !panel) return null;
  return (
    <div className="frame-plugins">
      {c.untrusted.length > 0 && (
        <button className="plugin-pending" title={t.pendingTip} onClick={() => void trustAll()}>
          <IShield size={12} /> {t.pending(c.untrusted.length)}
        </button>
      )}
      {c.menus.map((m) => <Menu key={`${m.scope}:${m.plugin}:${m.id}`} menu={m} commands={c.commands} onRun={run} />)}
      {panel && <PanelHost panel={panel} commands={c.commands} project={project} onClose={() => setPanel(null)} report={report} />}
      {toast && createPortal(
        <div className={`plugin-toast ${toast.tone}`} role="status">
          <div className="plugin-toast-head">
            {toast.tone === 'run' && <span className="spinner sm" />}
            <span className="plugin-toast-title">{toast.title}</span>
            {toast.tone !== 'run' && <button className="icon-btn sm" title={t.close} onClick={() => setToast(null)}><IClose size={11} /></button>}
          </div>
          {toast.tone !== 'run' && toast.output !== undefined && (
            <pre className="plugin-toast-out">{toast.output || t.noOutput}</pre>
          )}
        </div>,
        document.body,
      )}
    </div>
  );
}
