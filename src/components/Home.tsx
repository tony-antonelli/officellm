// Trang chủ kiểu Word: hàng "Tạo mới" theo loại, danh sách dự án gần đây có ảnh trang đầu.
import { useEffect, useMemo, useState } from 'react';
import { open } from '@tauri-apps/plugin-dialog';
import { api, llmName, timeAgo, type Llm, type Recent } from '../lib/api';
import { thumbnail } from '../lib/thumbs';
import { IDoc, IFolder, IHome, IPlus, ISearch, ISheet, ISlides, ISpark, ITrash } from './Icons';
import NewProjectDialog from './NewProjectDialog';

function greeting() {
  const h = new Date().getHours();
  return h < 11 ? 'Chào buổi sáng' : h < 14 ? 'Chào buổi trưa' : h < 18 ? 'Chào buổi chiều' : 'Chào buổi tối';
}

function Thumb({ project, has }: { project: string; has: boolean }) {
  const [url, setUrl] = useState<string | null>(null);
  useEffect(() => { if (has) thumbnail(project).then(setUrl); }, [project, has]);
  return (
    <div className="thumb">
      {url ? <img src={url} alt="" /> : <div className="thumb-empty"><IDoc size={28} /></div>}
    </div>
  );
}

export default function Home({ llms, onOpen }: { llms: Llm[]; onOpen: (path: string) => void }) {
  const [recent, setRecent] = useState<Recent[]>([]);
  const [creating, setCreating] = useState<string | null>(null);
  const [q, setQ] = useState('');
  const [error, setError] = useState('');

  const reload = () => api.listRecent().then(setRecent);
  useEffect(() => { reload(); }, []);

  const shown = useMemo(() => recent.filter((r) => !q || r.name.toLowerCase().includes(q.toLowerCase()) || r.path.toLowerCase().includes(q.toLowerCase())), [recent, q]);

  const openFolder = async () => {
    const dir = await open({ directory: true, title: 'Mở thư mục dự án OfficeLLM' });
    if (!dir || Array.isArray(dir)) return;
    try { await api.openProject(dir); onOpen(dir); } catch (e) { setError(String(e)); }
  };
  const openRecent = async (r: Recent) => {
    if (!r.exists) { setError(`Không còn thấy dự án ở ${r.path}.`); return; }
    onOpen(r.path);
  };
  const available = llms.filter((l) => l.available && l.supported);

  return (
    <div className="shell">
      <aside className="sidebar">
        <div className="drag-strip" data-tauri-drag-region />
        <div className="brand"><ISpark size={18} /> OfficeLLM</div>
        <nav className="nav">
          <button className="nav-item active"><IHome /> Trang chủ</button>
          <button className="nav-item" onClick={openFolder}><IFolder /> Mở thư mục…</button>
        </nav>
        <div className="side-label">LLM trên máy</div>
        <div className="llm-list">
          {llms.length === 0 && <div className="muted pad">Đang dò…</div>}
          {llms.map((l) => (
            <div key={l.id} className={`llm-row ${l.available ? 'ok' : ''}`} title={l.available ? `${l.path}\n${l.version}` : l.hint}>
              <span className="llm-dot" />
              <span className="llm-name">{l.name}</span>
              <span className="llm-ver">{!l.supported ? 'sắp có' : l.available ? (l.version.match(/\d+\.\d+(\.\d+)?/)?.[0] || 'có') : 'chưa cài'}</span>
            </div>
          ))}
        </div>
      </aside>

      <main className="home">
        <div className="drag-strip" data-tauri-drag-region />
        <div className="home-inner">
          <h1 className="home-title">{greeting()}</h1>
          <p className="home-sub">Viết báo cáo cùng {available.length ? available.map((l) => l.name).join(' hoặc ') : 'LLM cài trên máy'}. Bản PDF tự cập nhật mỗi lần lưu.</p>

          <section>
            <div className="section-head"><h2>Tạo mới</h2></div>
            <div className="new-row">
              <button className="new-card" onClick={() => setCreating('docs')}>
                <div className="new-art docs"><IDoc size={30} /><span className="new-plus"><IPlus size={14} /></span></div>
                <div className="new-name">Docs</div>
                <div className="new-desc">Báo cáo, đồ án, bài viết (LaTeX → PDF)</div>
              </button>
              <button className="new-card soon" disabled>
                <div className="new-art slides"><ISlides size={30} /></div>
                <div className="new-name">Slides <span className="soon-tag">sắp có</span></div>
                <div className="new-desc">Slide thuyết trình, bảo vệ</div>
              </button>
              <button className="new-card soon" disabled>
                <div className="new-art sheet"><ISheet size={30} /></div>
                <div className="new-name">Sheets <span className="soon-tag">sắp có</span></div>
                <div className="new-desc">Bảng số liệu, biểu đồ</div>
              </button>
            </div>
          </section>

          <section>
            <div className="section-head">
              <h2>Gần đây</h2>
              <div className="search"><ISearch /><input placeholder="Tìm dự án…" value={q} onChange={(e) => setQ(e.target.value)} /></div>
            </div>
            {error && <div className="banner err" onClick={() => setError('')}>{error}</div>}
            {shown.length === 0 ? (
              <div className="empty-state">
                <IDoc size={28} />
                <div>Chưa có dự án nào. Bấm <b>Docs</b> ở trên để bắt đầu, hoặc mở một thư mục dự án có sẵn.</div>
              </div>
            ) : (
              <div className="recent-grid">
                {shown.map((r) => (
                  <div key={r.path} className={`recent-card ${r.exists ? '' : 'missing'}`} onClick={() => openRecent(r)} title={r.path}>
                    <Thumb project={r.path} has={r.hasPdf} />
                    <div className="recent-meta">
                      <div className="recent-name"><IDoc size={14} /> <span className="ellipsis">{r.name}</span></div>
                      <div className="recent-sub">{r.exists ? `${llmName(r.llm)} · ${timeAgo(r.opened)}` : 'Không còn thư mục'}</div>
                    </div>
                    <button className="card-x" title="Bỏ khỏi danh sách" onClick={(e) => { e.stopPropagation(); api.removeRecent(r.path).then(reload); }}><ITrash size={14} /></button>
                  </div>
                ))}
              </div>
            )}
          </section>
        </div>
      </main>

      {creating && (
        <NewProjectDialog
          kind={creating}
          llms={llms}
          onClose={() => setCreating(null)}
          onCreated={(p) => { setCreating(null); onOpen(p); }}
        />
      )}
    </div>
  );
}
