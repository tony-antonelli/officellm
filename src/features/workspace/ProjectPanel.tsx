import { type ReactNode, useEffect, useMemo, useRef, useState } from 'react';
import { timeAgo } from '../../shared/format';
import { useT } from '../../shared/i18n';
import { llmName } from '../../shared/llm';
import { LlmIcon } from '../../shared/ui/LlmIcon';
import type { Conversation, Llm, Manifest } from '../../shared/types';
import { IChat, IChevron, IClose, ICopy, IDots, IHistory, IPlus, IReveal, ISave, ISearch, ISidebar, ISpark, ITrash } from '../../shared/ui/Icons';
import { revealItemInDir } from '@tauri-apps/plugin-opener';
import { fileName } from '../packages/openPackage';
import { saveAsPackage } from '../packages/saveAs';
import type { PackageInfo } from '../packages/usePackage';
import { PanelHeader, PanelSection } from '../../shared/ui/Panel';
import SourceTree from '../editor/SourceTree';
import type { SourceState } from '../editor/SourceView';
import type { View } from './view';

export type Mode = 'chat' | 'source';

export type ConvPatch = { title?: string; pinned?: boolean; archived?: boolean };

export default function ProjectPanel(props: {
  path: string;
  m: Manifest;
  view: View;
  onView: (v: View) => void;
  mode: Mode;
  source: SourceState;
  onSource: (file: string, line?: number) => void;
  llms: Llm[];
  active: string | null;
  draftActive: boolean;
  running: Set<string>;
  waiting: Set<string>;
  unread: Set<string>;
  width: number;
  searchToken: number;
  onOpen: (id: string) => void;
  onNew: () => void;
  onUpdate: (c: Conversation, patch: ConvPatch) => void;
  onDelete: (c: Conversation) => void;
  onCollapse: () => void;
  onResizeStart: (e: React.MouseEvent) => void;
  pkg: PackageInfo | null;
  cover?: ReactNode;
  onFork?: () => void;
  learn?: boolean;
}) {
  const { m, running, waiting, unread } = props;
  const t = useT();
  const [q, setQ] = useState('');
  const [searching, setSearching] = useState(false);
  const [archiveOpen, setArchiveOpen] = useState(false);
  const [menu, setMenu] = useState<string | null>(null);
  const [renaming, setRenaming] = useState<string | null>(null);
  const [projectMenu, setProjectMenu] = useState(false);
  const search = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (!projectMenu) return;
    const down = (e: MouseEvent) => { if (!(e.target as HTMLElement).closest('.panel-menu, .panel-title-btn')) setProjectMenu(false); };
    const key = (e: KeyboardEvent) => { if (e.key === 'Escape') setProjectMenu(false); };
    window.addEventListener('mousedown', down);
    window.addEventListener('keydown', key);
    return () => { window.removeEventListener('mousedown', down); window.removeEventListener('keydown', key); };
  }, [projectMenu]);

  useEffect(() => {
    if (!props.searchToken) return;
    setSearching(true);
    requestAnimationFrame(() => search.current?.focus());
  }, [props.searchToken]);

  const groups = useMemo(() => {
    const needle = q.toLowerCase();
    const all = m.conversations
      .filter((c) => !!c.learn === !!props.learn)
      .filter((c) => !needle || `${c.title} ${c.purpose} ${c.last}`.toLowerCase().includes(needle))
      .sort((a, b) => b.updated - a.updated);
    return {
      pinned: all.filter((c) => c.pinned && !c.archived),
      recent: all.filter((c) => !c.pinned && !c.archived),
      archived: all.filter((c) => c.archived),
    };
  }, [m, q, props.learn]);

  const status = (c: Conversation) => (waiting.has(c.id) ? 'wait' : running.has(c.id) ? 'run' : unread.has(c.id) ? 'unread' : '');
  const subtitle = (c: Conversation) => (waiting.has(c.id) ? t.panel.waiting : running.has(c.id) ? t.panel.working : `${llmName(c.llm, props.llms)} · ${timeAgo(c.updated)}`);
  const act = (f: () => void) => () => { setMenu(null); f(); };
  const closeSearch = () => { setQ(''); setSearching(false); };

  const row = (c: Conversation) => {
    const st = status(c);
    return (
      <li
        key={c.id}
        className={`prow ${props.active === c.id ? 'active' : ''} ${st === 'unread' ? 'unread' : ''} ${menu === c.id ? 'menu-open' : ''}`}
        onClick={() => { if (props.active !== c.id) props.onOpen(c.id); }}
      >
        <span className={`prow-ic ${st}`}>{st ? <span className="dot" /> : <IChat />}</span>
        <span className="prow-text">
          {renaming === c.id
            ? <input className="edit-input" autoFocus defaultValue={c.title} onClick={(e) => e.stopPropagation()}
                onBlur={(e) => { setRenaming(null); const t = e.target.value.trim(); if (t && t !== c.title) props.onUpdate(c, { title: t }); }}
                onKeyDown={(e) => { if (e.key === 'Enter') (e.target as HTMLInputElement).blur(); if (e.key === 'Escape') setRenaming(null); }} />
            : <span className="prow-label">{c.title || t.panel.untitled}</span>}
          <span className="prow-desc"><LlmIcon id={c.llm} size={11} /> {subtitle(c)}</span>
        </span>
        <button className="icon-btn sm prow-more" title={t.panel.options} onClick={(e) => { e.stopPropagation(); setMenu(menu === c.id ? null : c.id); }}><IDots /></button>
        {menu === c.id && (
          <div className="menu" onMouseLeave={() => setMenu(null)} onClick={(e) => e.stopPropagation()}>
            <button onClick={act(() => setRenaming(c.id))}>{t.panel.rename}</button>
            <button onClick={act(() => props.onUpdate(c, { pinned: !c.pinned }))}>{c.pinned ? t.panel.unpin : t.panel.pin}</button>
            <button onClick={act(() => props.onUpdate(c, { archived: !c.archived }))}>{c.archived ? t.panel.unarchive : t.panel.archive}</button>
            <button className="danger" disabled={running.has(c.id)} onClick={act(() => props.onDelete(c))}><ITrash size={13} /> {t.common.delete}</button>
          </div>
        )}
      </li>
    );
  };

  const empty = !groups.pinned.length && !groups.recent.length;

  return (
    <aside className="panel" style={{ width: props.width }}>
      <PanelHeader title={(
        <button className="panel-title-btn" title={props.path} aria-label={t.panel.projectMenu} aria-expanded={projectMenu} onClick={() => setProjectMenu((v) => !v)}>
          <span className="ellipsis">{m.name}</span><IChevron size={12} />
        </button>
      )}>
        {props.mode === 'chat' && <button className="icon-btn sm" title={t.panel.search} aria-pressed={searching} onClick={() => (searching ? closeSearch() : setSearching(true))}><ISearch /></button>}
        <button className="icon-btn sm" title={t.panel.collapse} onClick={props.onCollapse}><ISidebar /></button>
      </PanelHeader>
      {projectMenu && (
        <div className="menu panel-menu">
          <button className={props.view.kind === 'history' ? 'on' : ''} onClick={() => { setProjectMenu(false); props.onView({ kind: 'history' }); }}><IHistory size={14} /> {t.panel.history}</button>
          {props.pkg
            ? <button onClick={() => { setProjectMenu(false); revealItemInDir(props.pkg!.source); }}><IReveal size={14} /> {t.packages.reveal}</button>
            : <button onClick={() => { setProjectMenu(false); revealItemInDir(`${props.path}/officellm.json`); }}><IReveal size={14} /> {t.panel.revealProject}</button>}
          {!props.pkg && <button onClick={() => { setProjectMenu(false); void saveAsPackage(props.path, m.name, t); }}><ISave size={14} /> {t.packages.saveAs}</button>}
          {props.onFork && <button title={t.sync.forkTip} onClick={() => { setProjectMenu(false); props.onFork?.(); }}><ICopy size={14} /> {t.sync.fork}</button>}
          {props.pkg && (
            <div className="menu-note">
              {t.packages.autosave(fileName(props.pkg.source))}
              {props.pkg.savedAt && <> · {t.packages.savedAt(new Date(props.pkg.savedAt).toLocaleTimeString(t.locale, { hour: '2-digit', minute: '2-digit' }))}</>}
            </div>
          )}
        </div>
      )}
      {searching && props.mode === 'chat' && (
        <div className="panel-search">
          <ISearch size={14} />
          <input ref={search} autoFocus placeholder={t.panel.searchPlaceholder} value={q}
            onChange={(e) => setQ(e.target.value)}
            onKeyDown={(e) => { if (e.key === 'Escape') closeSearch(); }} />
          <button className="icon-btn sm" title={t.common.close} onClick={closeSearch}><IClose size={12} /></button>
        </div>
      )}
      <div className="panel-body">
        {props.mode === 'source' && <SourceTree s={props.source} active={props.view.kind === 'source'} onOpen={props.onSource} />}
        {props.mode === 'chat' && <>
        {groups.pinned.length > 0 && <PanelSection label={t.panel.pinned} count={groups.pinned.length}>{groups.pinned.map(row)}</PanelSection>}
        {(groups.recent.length > 0 || empty || !q) && (
          <PanelSection
            label={q ? t.panel.results : props.learn ? t.learn.conversations : t.panel.conversations}
            action={!q && <button className="icon-btn xs" title={props.learn ? t.learn.newConversation : t.panel.newConversation} onClick={props.onNew}><IPlus size={13} /></button>}
          >
            {!q && (
              <li>
                <button className={`prow new ${props.draftActive ? 'active' : ''}`} onClick={props.onNew}>
                  <span className="prow-ic"><ISpark /></span>
                  <span className="prow-label">{props.learn ? t.learn.newConversation : t.panel.newConversation}</span>
                </button>
              </li>
            )}
            {groups.recent.length ? groups.recent.map(row) : q ? <li className="panel-empty">{t.panel.noResults}</li> : null}
          </PanelSection>
        )}
        {groups.archived.length > 0 && (
          <PanelSection label={t.panel.archived} count={groups.archived.length} collapsed={!archiveOpen && !q} onToggle={() => setArchiveOpen((v) => !v)}>
            {groups.archived.map(row)}
          </PanelSection>
        )}
        </>}
      </div>
      {props.cover && <div className="panel-cover">{props.cover}</div>}
      <div className="panel-resize" title={t.panel.resize} onMouseDown={props.onResizeStart} />
    </aside>
  );
}
