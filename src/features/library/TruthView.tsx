import { open } from '@tauri-apps/plugin-dialog';
import { revealItemInDir } from '@tauri-apps/plugin-opener';
import { useEffect, useRef, useState } from 'react';
import { filesApi, projectsApi } from '../../shared/api/client';
import { baseName, fmtSize, timeAgo } from '../../shared/format';
import { useT } from '../../shared/i18n';
import type { Manifest, Recent, Truth } from '../../shared/types';
import EditableText from '../../shared/ui/EditableText';
import { IClose, IDoc, IFile, IFolder, IInfo, ILink, IRefresh, IReveal, ISheet, ISlides, ITrash, ITruth } from '../../shared/ui/Icons';
import { DOC_KINDS } from '../home/docKinds';
import AddDialog, { type Pending } from './AddDialog';
import PathsDialog from './PathsDialog';
import { EditorBadge, useEditors } from '../collab/Editors';
import { inShared, TransferLine, relTo, touches, useIncoming, useTransfer, waitingFor } from '../sync/Transfer';

export default function TruthView({ path, m, setM, pending, setPending }: { path: string; m: Manifest; setM: (m: Manifest) => void; pending: Pending | null; setPending: (p: Pending | null) => void }) {
  const tr = useT();
  const [pasting, setPasting] = useState(false);
  const [missing, setMissing] = useState<Set<string>>(new Set());
  const [linking, setLinking] = useState(false);
  const [recent, setRecent] = useState<Recent[]>([]);
  const transfer = useTransfer(path);
  const editors = useEditors(path, 'truth');
  const { incoming: waiting, tick } = useIncoming(path);
  const copied = useRef<string | null>(null);
  if (transfer?.item) copied.current = transfer.item;
  if (!transfer) copied.current = null;
  const anyRow = !!transfer && m.truth.some((t) => touches(transfer, path, t.id, t.path));
  const onRow = (t: Truth) => touches(transfer, path, t.id, t.path)
    || (!anyRow && transfer?.kind === 'upload' && copied.current === t.id);
  const incoming = !!transfer && transfer.kind === 'download' && inShared(transfer.path)
    && !m.truth.some((t) => { const rel = relTo(path, t.path); return !!rel && transfer.path.startsWith(`${rel}/`); });
  useEffect(() => { projectsApi.listRecent().then(setRecent).catch(() => {}); }, [m.truth.length, linking]);
  const known = (p: string) => recent.find((r) => r.path === p);
  const kindName = (k: string) => DOC_KINDS.find((d) => d.id === (k || 'docs'))?.name || k;
  const kindIcon = (k: string) => ((k || 'docs') === 'slides' ? <ISlides /> : k === 'sheets' ? <ISheet /> : <IDoc />);
  const linkable = recent.filter((r) => r.exists && r.path !== path);
  const linkProject = async (r: Recent) => {
    setM(await projectsApi.apply(path, { op: 'addTruth', paths: [r.path], description: '' }));
    setLinking(false);
  };

  useEffect(() => {
    if (!m.truth.length) { setMissing(new Set()); return; }
    let live = true;
    const check = () => filesApi.stat(m.truth.filter((t) => !t.inactive).map((t) => t.path))
      .then((s) => { if (live) setMissing(new Set(s.filter((x) => !x.exists).map((x) => x.path))); })
      .catch(() => {});
    void check();
    window.addEventListener('focus', check);
    return () => { live = false; window.removeEventListener('focus', check); };
  }, [m.truth, tick]);

  const add = async (directory: boolean) => {
    const r = await open({ directory, multiple: true, title: directory ? tr.library.attachFolder : tr.library.attachFile });
    if (!r) return;
    setPending({ mode: 'truth', paths: Array.isArray(r) ? r : [r] });
  };

  const relink = async (t: Truth) => {
    const r = await open({ directory: t.kind !== 'file', multiple: false, title: t.inactive ? tr.library.attach : tr.library.relink });
    if (!r || Array.isArray(r)) return;
    setM(await projectsApi.apply(path, { op: 'attachTruth', id: t.id, path: r }));
  };

  const upd = (t: Truth, description: string) => projectsApi.apply(path, { op: 'updateTruth', id: t.id, description }).then(setM);
  return (
    <div className="lib" data-drop="truth">
      <div className="lib-head">
        <div>
          <h2><ITruth /> {tr.library.truth}</h2>
          <p>{tr.library.truthIntro}</p>
        </div>
        <div className="lib-actions">
          <button className="btn ghost" onClick={() => setPasting(true)}><ILink /> {tr.library.pastePath}</button>
          <button className="btn ghost" onClick={() => setLinking(true)} title={tr.library.linkProjectTip}><IDoc /> {tr.library.linkProject}</button>
          <button className="btn ghost" onClick={() => add(false)}><IFile /> {tr.library.attachFile}</button>
          <button className="btn primary" onClick={() => add(true)}><IFolder /> {tr.library.attachFolder}</button>
        </div>
      </div>
      {incoming && transfer && (
        <div className="lib-incoming">
          <div className="lib-incoming-title">{tr.sync.transferIncoming}</div>
          <TransferLine transfer={transfer} />
        </div>
      )}
      {m.truth.length === 0 ? (
        <div className="empty-state"><ITruth size={28} /><div>{tr.library.truthEmpty}</div></div>
      ) : (
        <div className="lib-list">
          {m.truth.map((t) => {
            const off = !!t.inactive;
            const wait = off ? null : waitingFor(waiting, path, t.path);
            const moving = !!transfer && onRow(t);
            const gone = !off && !wait && !moving && missing.has(t.path);
            const name = off ? t.label || tr.library.unshared : t.kind === 'project' ? known(t.path)?.name || baseName(t.path) : baseName(t.path);
            return (
              <div key={t.id} className={`lib-row ${gone ? 'gone' : ''} ${off ? 'off' : ''}`}>
                <div className={`lib-ic ${t.kind === 'project' ? 'project' : ''}`}>{t.kind === 'project' ? kindIcon(known(t.path)?.kind || '') : t.kind === 'folder' ? <IFolder /> : <IFile />}</div>
                <div className="lib-main">
                  <div className="lib-name">
                    {name}{' '}
                    <span className="tag">{t.kind === 'project' ? tr.library.projectTag(kindName(known(t.path)?.kind || '')) : t.kind === 'folder' ? tr.library.folder : tr.library.file}</span>
                    {off && <span className="tag unshared" title={tr.library.unsharedTip}><IInfo size={11} /> {tr.library.unshared}</span>}
                    {wait && !moving && <span className="tag waiting" title={tr.sync.waitingTip}><span className="spin" /> {tr.sync.waiting}</span>}
                    {gone && <span className="tag missing" title={tr.library.missingTip}><IInfo size={11} /> {tr.library.missing}</span>}
                  </div>
                  {off
                    ? <div className="lib-path unshared-hint">{tr.library.unsharedPath}</div>
                    : <code className="lib-path ellipsis" title={t.path}>{t.path}</code>}
                  {moving && transfer && <TransferLine transfer={transfer} compact />}
                  {wait && !moving && <div className="lib-waiting">{tr.sync.waitingDetail(wait.files, fmtSize(wait.bytes))}</div>}
                  <EditableText multiline value={t.description} placeholder={tr.library.truthDescPlaceholder} onSave={(v) => upd(t, v)} />
                </div>
                <div className="lib-side">
                  <EditorBadge path={path} kind="truth" target={t.id} title={name} known={editors} />
                  <span className="muted">{timeAgo(editors.edits[t.id]?.at ?? t.added)}</span>
                  {off
                    ? <button className="btn sm primary" onClick={() => relink(t)}>{t.kind === 'file' ? <IFile size={13} /> : <IFolder size={13} />} {tr.library.attach}</button>
                    : gone
                    ? <button className="btn sm soft" onClick={() => relink(t)}><IRefresh size={13} /> {tr.library.relink}</button>
                    : <button className="icon-btn" title={tr.common.revealInFinder} onClick={() => revealItemInDir(t.path)}><IReveal /></button>}
                  <button className="icon-btn danger" title={tr.library.detach} onClick={() => projectsApi.apply(path, { op: 'removeTruth', id: t.id }).then(setM)}><ITrash /></button>
                </div>
              </div>
            );
          })}
        </div>
      )}
      {pending?.mode === 'truth' && (
        <AddDialog pending={pending} onCancel={() => setPending(null)}
          onDone={(_t, d) => { projectsApi.apply(path, { op: 'addTruth', paths: pending.paths, description: d }).then(setM); setPending(null); }} />
      )}
      {linking && (
        <div className="modal-back" onMouseDown={(e) => { if (e.target === e.currentTarget) setLinking(false); }}>
          <div className="modal link-modal" onKeyDown={(e) => { if (e.key === 'Escape') setLinking(false); }}>
            <div className="modal-head">
              <div className="modal-title">{tr.library.linkProjectTitle}</div>
              <div className="modal-sub">{tr.library.linkProjectSub}</div>
              <button className="icon-btn modal-x" onClick={() => setLinking(false)} title={tr.common.cancel}><IClose /></button>
            </div>
            {linkable.length === 0 ? <div className="muted link-empty">{tr.library.noProjects}</div> : (
              <div className="link-list">
                {linkable.map((r) => {
                  const done = m.truth.some((t) => t.path === r.path);
                  return (
                    <button key={r.path} className="link-row" disabled={done} onClick={() => linkProject(r)} autoFocus={false}>
                      <span className={`link-ic ${r.kind || 'docs'}`}>{kindIcon(r.kind)}</span>
                      <span className="link-main">
                        <span className="link-name">{r.name}</span>
                        <code className="link-path ellipsis">{r.path}</code>
                      </span>
                      <span className="tag">{done ? tr.library.linked : kindName(r.kind)}</span>
                    </button>
                  );
                })}
              </div>
            )}
          </div>
        </div>
      )}
      {pasting && (
        <PathsDialog project={path} onCancel={() => setPasting(false)}
          onDone={async (paths, description) => {
            setM(await projectsApi.apply(path, { op: 'addTruth', paths, description }));
            setPasting(false);
          }} />
      )}
    </div>
  );
}
