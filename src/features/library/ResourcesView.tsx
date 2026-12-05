import { useState } from 'react';
import { open } from '@tauri-apps/plugin-dialog';
import { openUrl, revealItemInDir } from '@tauri-apps/plugin-opener';
import { projectsApi } from '../../shared/api/client';
import { assetUrl } from '../../shared/format';
import { useT } from '../../shared/i18n';
import type { Manifest, Resource } from '../../shared/types';
import EditableText from '../../shared/ui/EditableText';
import { ICopy, IFile, IImage, ILink, IPlus, ITrash } from '../../shared/ui/Icons';
import AddDialog, { type Pending } from './AddDialog';
import { EditorBadge, useEditors } from '../collab/Editors';

export default function ResourcesView({ path, m, setM, pending, setPending, onUse }: {
  path: string; m: Manifest; setM: (m: Manifest) => void; pending: Pending | null; setPending: (p: Pending | null) => void; onUse: (r: Resource) => void;
}) {
  const t = useT();
  const [copied, setCopied] = useState('');
  const editors = useEditors(path, 'resource');
  const addFiles = async () => {
    const r = await open({ multiple: true, title: t.library.addFilesTitle, filters: [{ name: t.library.filesFilter, extensions: ['png', 'jpg', 'jpeg', 'gif', 'webp', 'svg', 'pdf', 'eps', 'csv', 'xlsx', 'txt', 'md', 'docx'] }] });
    if (!r) return;
    setPending({ mode: 'res-files', paths: Array.isArray(r) ? r : [r] });
  };
  const snippet = (r: Resource) => (r.kind === 'link' ? `\\url{${r.url}}` : r.kind === 'image'
    ? `\\begin{figure}[htbp]\n\\centering\n\\includegraphics[width=0.8\\linewidth]{${r.path}}\n\\caption{${r.title}}\n\\end{figure}`
    : r.path);
  const copy = (r: Resource) => { navigator.clipboard.writeText(snippet(r)); setCopied(r.id); setTimeout(() => setCopied(''), 1500); };
  const upd = (r: Resource, patch: Partial<Resource>) => projectsApi.apply(path, { op: 'updateResource', id: r.id, title: patch.title ?? r.title, description: patch.description ?? r.description }).then(setM);

  return (
    <div className="lib" data-drop="resources">
      <div className="lib-head">
        <div>
          <h2><IImage /> {t.library.resources}</h2>
          <p>{t.library.resIntro}</p>
        </div>
        <div className="lib-actions">
          <button className="btn ghost" onClick={() => setPending({ mode: 'res-link', paths: [] })}><ILink /> {t.library.addLink}</button>
          <button className="btn primary" onClick={addFiles}><IPlus /> {t.library.addFiles}</button>
        </div>
      </div>
      {m.resources.length === 0 ? (
        <div className="empty-state"><IImage size={28} /><div>{t.library.resEmpty}</div></div>
      ) : (
        <div className="res-grid">
          {m.resources.map((r) => (
            <div key={r.id} className="res-card">
              <div className="res-art" onClick={() => (r.kind === 'link' ? openUrl(r.url) : revealItemInDir(`${path}/${r.path}`))}>
                {r.kind === 'image' && /\.(png|jpe?g|gif|webp|svg)$/i.test(r.path)
                  ? <img src={assetUrl(`${path}/${r.path}`)} alt="" />
                  : <div className="res-ic">{r.kind === 'link' ? <ILink size={26} /> : <IFile size={26} />}</div>}
              </div>
              <div className="res-body">
                <EditableText value={r.title} placeholder={t.library.namePlaceholder} onSave={(v) => upd(r, { title: v })} />
                <div className="res-loc ellipsis" title={r.kind === 'link' ? r.url : r.path}>{r.kind === 'link' ? r.url : r.path}</div>
                <EditableText multiline value={r.description} placeholder={t.library.resDescPlaceholder} onSave={(v) => upd(r, { description: v })} />
              </div>
              <div className="res-actions">
                <EditorBadge path={path} kind="resource" target={r.id} title={r.title || r.path} known={editors} />
                <button className="btn ghost sm" onClick={() => onUse(r)} title={t.library.useInChatTip}>{t.library.useInChat}</button>
                <button className="icon-btn" title={t.library.copyLatex} onClick={() => copy(r)}>{copied === r.id ? '✓' : <ICopy />}</button>
                <button className="icon-btn danger" title={t.common.delete} onClick={() => projectsApi.apply(path, { op: 'removeResource', id: r.id }).then(setM)}><ITrash /></button>
              </div>
            </div>
          ))}
        </div>
      )}
      {pending && pending.mode !== 'truth' && (
        <AddDialog pending={pending} onCancel={() => setPending(null)}
          onDone={(title, d, url) => {
            const op = pending.mode === 'res-link'
              ? projectsApi.apply(path, { op: 'addResourceLink', url, title: title || url, description: d })
              : projectsApi.apply(path, { op: 'addResourceFiles', paths: pending.paths, title, description: d });
            op.then(setM);
            setPending(null);
          }} />
      )}
    </div>
  );
}
