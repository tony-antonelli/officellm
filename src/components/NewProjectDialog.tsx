// Hộp thoại tạo dự án: tên, mẫu, LLM cài trên máy, nơi lưu.
import { useEffect, useState } from 'react';
import { open } from '@tauri-apps/plugin-dialog';
import { api, type Llm, type Template } from '../lib/api';
import { IFolder } from './Icons';

export default function NewProjectDialog({ kind, llms, onClose, onCreated }: {
  kind: string; llms: Llm[]; onClose: () => void; onCreated: (path: string) => void;
}) {
  const [name, setName] = useState('');
  const [templates, setTemplates] = useState<Template[]>([]);
  const [template, setTemplate] = useState('');
  const usable = llms.filter((l) => l.supported);
  const [llm, setLlm] = useState(() => (llms.find((l) => l.available && l.supported)?.id) || 'claude');
  const [parent, setParent] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');

  useEffect(() => {
    api.listTemplates().then((t) => { setTemplates(t); setTemplate((t.find((x) => x.id === 'bao-cao-chung') || t[0])?.id || ''); });
    api.defaultParentDir().then(setParent);
  }, []);
  useEffect(() => { if (!llms.find((l) => l.id === llm && l.available)) { const a = llms.find((l) => l.available && l.supported); if (a) setLlm(a.id); } }, [llms]);

  const pick = async () => {
    const d = await open({ directory: true, title: 'Chọn nơi lưu dự án', defaultPath: parent });
    if (d && !Array.isArray(d)) setParent(d);
  };
  const create = async () => {
    setBusy(true); setError('');
    try {
      const r = await api.createProject({ name, parent, llm, template, kind });
      onCreated(r.path);
    } catch (e) { setError(String(e)); setBusy(false); }
  };
  const chosen = llms.find((l) => l.id === llm);

  return (
    <div className="modal-back" onMouseDown={(e) => { if (e.target === e.currentTarget) onClose(); }}>
      <div className="modal" onKeyDown={(e) => { if (e.key === 'Escape') onClose(); }}>
        <div className="modal-head">
          <div className="modal-title">Dự án Docs mới</div>
          <div className="modal-sub">Mỗi dự án là một thư mục: nguồn LaTeX, tài nguyên, lịch sử hội thoại.</div>
        </div>
        <label className="field">
          <span>Tên dự án</span>
          <input autoFocus value={name} onChange={(e) => setName(e.target.value)} placeholder="Ví dụ: Đồ án tốt nghiệp — Hệ thống X"
            onKeyDown={(e) => { if (e.key === 'Enter' && name.trim() && !busy) create(); }} />
        </label>

        <div className="field">
          <span>Mẫu</span>
          <div className="choice-grid">
            {templates.map((t) => (
              <button key={t.id} className={`choice ${template === t.id ? 'on' : ''}`} onClick={() => setTemplate(t.id)}>
                <div className="choice-name">{t.name}</div>
                <div className="choice-desc">{t.description}</div>
              </button>
            ))}
          </div>
        </div>

        <div className="field">
          <span>LLM viết cùng</span>
          <div className="choice-row">
            {usable.map((l) => (
              <button key={l.id} disabled={!l.available} className={`choice small ${llm === l.id ? 'on' : ''}`} onClick={() => setLlm(l.id)} title={l.available ? l.path : l.hint}>
                <div className="choice-name">{l.name}</div>
                <div className="choice-desc">{l.available ? (l.version || 'đã cài') : 'chưa cài trên máy'}</div>
              </button>
            ))}
          </div>
          {chosen && !chosen.available && <div className="hint">{chosen.hint}</div>}
          <div className="hint">Dùng bản CLI và tài khoản đã đăng nhập trên máy; không cần API key. Mỗi hội thoại vẫn đổi được LLM riêng.</div>
        </div>

        <div className="field">
          <span>Lưu tại</span>
          <div className="path-row">
            <code className="ellipsis">{parent}</code>
            <button className="btn ghost" onClick={pick}><IFolder /> Chọn…</button>
          </div>
        </div>

        {error && <div className="banner err">{error}</div>}
        <div className="modal-foot">
          <button className="btn ghost" onClick={onClose}>Huỷ</button>
          <button className="btn primary" disabled={!name.trim() || !template || busy || !llms.find((l) => l.id === llm && l.available)} onClick={create}>
            {busy ? 'Đang tạo…' : 'Tạo dự án'}
          </button>
        </div>
      </div>
    </div>
  );
}
