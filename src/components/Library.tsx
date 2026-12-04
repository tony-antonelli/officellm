// Nguồn tin cậy (tệp, thư mục, cả dự án code) và Tài nguyên (ảnh, tệp, link) của dự án.
// Mỗi lần gắn đều kèm mô tả; danh sách được ghi vào AGENTS.md để mọi hội thoại đều thấy.
import { useState } from 'react';
import { open } from '@tauri-apps/plugin-dialog';
import { openUrl, revealItemInDir } from '@tauri-apps/plugin-opener';
import { api, baseName, timeAgo, type Manifest, type Resource, type Truth } from '../lib/api';
import { assetUrl } from './ChatView';
import { ICopy, IEdit, IFile, IFolder, IImage, ILink, IPlus, IReveal, ITrash, ITruth } from './Icons';

type Pending = { mode: 'truth' | 'res-files' | 'res-link'; paths: string[] };

function AddDialog({ pending, onCancel, onDone }: { pending: Pending; onCancel: () => void; onDone: (title: string, description: string, url: string) => void }) {
  const [title, setTitle] = useState(pending.paths.length === 1 ? baseName(pending.paths[0]).replace(/\.[^.]+$/, '') : '');
  const [desc, setDesc] = useState('');
  const [url, setUrl] = useState('');
  const isTruth = pending.mode === 'truth';
  const isLink = pending.mode === 'res-link';
  const ok = isLink ? /^https?:\/\//.test(url.trim()) : true;
  return (
    <div className="modal-back" onMouseDown={(e) => { if (e.target === e.currentTarget) onCancel(); }}>
      <div className="modal">
        <div className="modal-head">
          <div className="modal-title">{isTruth ? 'Gắn nguồn tin cậy' : isLink ? 'Thêm link' : 'Thêm tài nguyên'}</div>
          <div className="modal-sub">{isTruth
            ? 'LLM sẽ đọc nguồn này trước khi viết phần liên quan, và coi nó là sự thật khi bài viết lệch.'
            : 'Tài nguyên dùng trong bài: ảnh được chép vào thư mục resources/ của dự án.'}</div>
        </div>
        {!isLink && (
          <div className="pick-list">
            {pending.paths.map((p) => <div key={p} className="pick-item"><IFile size={14} /><code className="ellipsis">{p}</code></div>)}
          </div>
        )}
        {isLink && <label className="field"><span>Đường dẫn</span><input autoFocus value={url} onChange={(e) => setUrl(e.target.value)} placeholder="https://…" /></label>}
        {!isTruth && (pending.paths.length <= 1) && <label className="field"><span>Tên</span><input value={title} onChange={(e) => setTitle(e.target.value)} placeholder="Tên ngắn để nhận ra" /></label>}
        <label className="field">
          <span>Mô tả</span>
          <textarea autoFocus={!isLink} rows={3} value={desc} onChange={(e) => setDesc(e.target.value)}
            placeholder={isTruth ? 'Ví dụ: mã nguồn hệ thống, coi là đúng khi mô tả kiến trúc và số liệu; thư mục docs/ là tài liệu thiết kế' : 'Ví dụ: sơ đồ kiến trúc tổng thể, dùng ở chương 2'} />
        </label>
        <div className="modal-foot">
          <button className="btn ghost" onClick={onCancel}>Huỷ</button>
          <button className="btn primary" disabled={!ok} onClick={() => onDone(title.trim(), desc.trim(), url.trim())}>Thêm</button>
        </div>
      </div>
    </div>
  );
}

function EditableText({ value, placeholder, onSave, multiline }: { value: string; placeholder: string; onSave: (v: string) => void; multiline?: boolean }) {
  const [editing, setEditing] = useState(false);
  const [v, setV] = useState(value);
  if (!editing) {
    return (
      <div className={`editable ${value ? '' : 'placeholder'}`} onClick={() => { setV(value); setEditing(true); }} title="Bấm để sửa">
        {value || placeholder} <IEdit size={12} />
      </div>
    );
  }
  const done = () => { setEditing(false); if (v.trim() !== value) onSave(v.trim()); };
  return multiline
    ? <textarea className="edit-input" autoFocus rows={2} value={v} onChange={(e) => setV(e.target.value)} onBlur={done} onKeyDown={(e) => { if (e.key === 'Enter' && !e.shiftKey) { e.preventDefault(); done(); } if (e.key === 'Escape') setEditing(false); }} />
    : <input className="edit-input" autoFocus value={v} onChange={(e) => setV(e.target.value)} onBlur={done} onKeyDown={(e) => { if (e.key === 'Enter') done(); if (e.key === 'Escape') setEditing(false); }} />;
}

export function TruthView({ path, m, setM, pending, setPending }: { path: string; m: Manifest; setM: (m: Manifest) => void; pending: Pending | null; setPending: (p: Pending | null) => void }) {
  const add = async (directory: boolean) => {
    const r = await open({ directory, multiple: true, title: directory ? 'Gắn thư mục / dự án' : 'Gắn tệp' });
    if (!r) return;
    setPending({ mode: 'truth', paths: Array.isArray(r) ? r : [r] });
  };
  const upd = (t: Truth, description: string) => api.op(path, { op: 'updateTruth', id: t.id, description }).then(setM);
  return (
    <div className="lib" data-drop="truth">
      <div className="lib-head">
        <div>
          <h2><ITruth /> Nguồn tin cậy</h2>
          <p>Tài liệu, mã nguồn, dự án mà bài viết phải bám theo. LLM đọc chúng trước khi viết, và theo chúng khi bài viết lệch. Kéo thả tệp hay thư mục vào đây để gắn.</p>
        </div>
        <div className="lib-actions">
          <button className="btn ghost" onClick={() => add(false)}><IFile /> Gắn tệp</button>
          <button className="btn primary" onClick={() => add(true)}><IFolder /> Gắn thư mục / dự án</button>
        </div>
      </div>
      {m.truth.length === 0 ? (
        <div className="empty-state"><ITruth size={28} /><div>Chưa gắn nguồn nào. Gắn mã nguồn, tài liệu thiết kế, số liệu đo… để LLM viết đúng.</div></div>
      ) : (
        <div className="lib-list">
          {m.truth.map((t) => (
            <div key={t.id} className="lib-row">
              <div className="lib-ic">{t.kind === 'folder' ? <IFolder /> : <IFile />}</div>
              <div className="lib-main">
                <div className="lib-name">{baseName(t.path)} <span className="tag">{t.kind === 'folder' ? 'thư mục' : 'tệp'}</span></div>
                <code className="lib-path ellipsis" title={t.path}>{t.path}</code>
                <EditableText multiline value={t.description} placeholder="Thêm mô tả: nguồn này là gì, dùng cho phần nào" onSave={(v) => upd(t, v)} />
              </div>
              <div className="lib-side">
                <span className="muted">{timeAgo(t.added)}</span>
                <button className="icon-btn" title="Mở trong Finder" onClick={() => revealItemInDir(t.path)}><IReveal /></button>
                <button className="icon-btn danger" title="Gỡ" onClick={() => api.op(path, { op: 'removeTruth', id: t.id }).then(setM)}><ITrash /></button>
              </div>
            </div>
          ))}
        </div>
      )}
      {pending?.mode === 'truth' && (
        <AddDialog pending={pending} onCancel={() => setPending(null)}
          onDone={(_t, d) => { api.op(path, { op: 'addTruth', paths: pending.paths, description: d }).then(setM); setPending(null); }} />
      )}
    </div>
  );
}

export function ResourcesView({ path, m, setM, pending, setPending, onUse }: {
  path: string; m: Manifest; setM: (m: Manifest) => void; pending: Pending | null; setPending: (p: Pending | null) => void; onUse: (r: Resource) => void;
}) {
  const [copied, setCopied] = useState('');
  const addFiles = async () => {
    const r = await open({ multiple: true, title: 'Thêm ảnh hoặc tệp', filters: [{ name: 'Ảnh và tệp', extensions: ['png', 'jpg', 'jpeg', 'gif', 'webp', 'svg', 'pdf', 'eps', 'csv', 'xlsx', 'txt', 'md', 'docx'] }] });
    if (!r) return;
    setPending({ mode: 'res-files', paths: Array.isArray(r) ? r : [r] });
  };
  const snippet = (r: Resource) => (r.kind === 'link' ? `\\url{${r.url}}` : r.kind === 'image'
    ? `\\begin{figure}[htbp]\n\\centering\n\\includegraphics[width=0.8\\linewidth]{${r.path}}\n\\caption{${r.title}}\n\\end{figure}`
    : r.path);
  const copy = (r: Resource) => { navigator.clipboard.writeText(snippet(r)); setCopied(r.id); setTimeout(() => setCopied(''), 1500); };
  const upd = (r: Resource, patch: Partial<Resource>) => api.op(path, { op: 'updateResource', id: r.id, title: patch.title ?? r.title, description: patch.description ?? r.description }).then(setM);

  return (
    <div className="lib" data-drop="resources">
      <div className="lib-head">
        <div>
          <h2><IImage /> Tài nguyên</h2>
          <p>Ảnh, sơ đồ, tệp số liệu và link dùng trong bài. Ảnh được chép vào <code>resources/</code>. Kéo thả vào đây để thêm.</p>
        </div>
        <div className="lib-actions">
          <button className="btn ghost" onClick={() => setPending({ mode: 'res-link', paths: [] })}><ILink /> Thêm link</button>
          <button className="btn primary" onClick={addFiles}><IPlus /> Thêm ảnh / tệp</button>
        </div>
      </div>
      {m.resources.length === 0 ? (
        <div className="empty-state"><IImage size={28} /><div>Chưa có tài nguyên. Thêm ảnh chụp màn hình, sơ đồ, bảng số liệu hay link tham khảo.</div></div>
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
                <EditableText value={r.title} placeholder="Đặt tên" onSave={(v) => upd(r, { title: v })} />
                <div className="res-loc ellipsis" title={r.kind === 'link' ? r.url : r.path}>{r.kind === 'link' ? r.url : r.path}</div>
                <EditableText multiline value={r.description} placeholder="Thêm mô tả: ảnh này là gì, dùng ở đâu" onSave={(v) => upd(r, { description: v })} />
              </div>
              <div className="res-actions">
                <button className="btn ghost sm" onClick={() => onUse(r)} title="Đưa vào khung chat">Dùng trong chat</button>
                <button className="icon-btn" title="Chép mã LaTeX" onClick={() => copy(r)}>{copied === r.id ? '✓' : <ICopy />}</button>
                <button className="icon-btn danger" title="Xoá" onClick={() => api.op(path, { op: 'removeResource', id: r.id }).then(setM)}><ITrash /></button>
              </div>
            </div>
          ))}
        </div>
      )}
      {pending && pending.mode !== 'truth' && (
        <AddDialog pending={pending} onCancel={() => setPending(null)}
          onDone={(t, d, url) => {
            const op = pending.mode === 'res-link'
              ? api.op(path, { op: 'addResourceLink', url, title: t || url, description: d })
              : api.op(path, { op: 'addResourceFiles', paths: pending.paths, title: t, description: d });
            op.then(setM);
            setPending(null);
          }} />
      )}
    </div>
  );
}

export type { Pending };
