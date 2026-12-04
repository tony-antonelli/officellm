// Khung chat của một hội thoại: luồng tin (Thread, vẽ bằng DOM để stream mượt) và ô soạn tin.
import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { open } from '@tauri-apps/plugin-dialog';
import { convertFileSrc } from '@tauri-apps/api/core';
import { api, baseName, llmName, toBase64, type Conversation, type Llm } from '../lib/api';
import { IClip, IClose, IFile } from './Icons';

export type Attachment =
  | { id: string; type: 'text' | 'region'; page: number; label: string; section: string; text: string; url?: string | null; path?: string | null; source?: any }
  | { id: string; type: 'file'; path: string; name: string; size: number; isImage: boolean; preview?: string };

export const isImagePath = (p: string) => /\.(png|jpe?g|gif|webp)$/i.test(p);
export const assetUrl = (p?: string | null) => (!p ? '' : p.startsWith('data:') || p.startsWith('http') ? p : convertFileSrc(p));

export function whereText(a: any) {
  const src = a.source ? ` · ${a.source.file}:${a.source.startLine}${a.source.endLine > a.source.startLine ? `–${a.source.endLine}` : ''}` : '';
  return `Trang ${a.label}${a.section ? ` · ${a.section}` : ''}${src}`;
}

function composePrompt(text: string, atts: Attachment[]) {
  const parts = atts.filter((a) => a.type !== 'file').map((a: any, i) => {
    const head = a.type === 'region' ? 'Vùng khoanh trên PDF' : 'Đoạn bôi đen trên PDF';
    const lines = [`[${head} #${i + 1}]`];
    lines.push(`- Trang: số in ở chân trang "${a.label}" (trang thứ ${a.page} của build/main.pdf)`);
    if (a.section) lines.push(`- Nằm trong: ${a.section}`);
    if (a.source) lines.push(`- Nguồn có khả năng: ${a.source.file}, dòng ${a.source.startLine}${a.source.endLine > a.source.startLine ? `–${a.source.endLine}` : ''} (khớp ${a.source.coverage}%)`);
    else lines.push('- Nguồn: chưa tự định vị được, hãy tìm theo nội dung bên dưới');
    if (a.text) lines.push('- Nội dung chữ:', ...a.text.split('\n').map((l: string) => `  > ${l}`));
    else lines.push('- Vùng này không có chữ (hình, bảng vẽ hoặc khoảng trống).');
    if (a.path) lines.push(`- Ảnh chụp vùng: ${a.path}`);
    return lines.join('\n');
  });
  return [...parts, text].filter(Boolean).join('\n\n');
}

const fmtSize = (n: number) => (n < 1024 ? `${n} B` : n < 1048576 ? `${(n / 1024).toFixed(0)} KB` : `${(n / 1048576).toFixed(1)} MB`);

export default function ChatView(props: {
  path: string;
  conv: Conversation | null; // null = hội thoại mới chưa gửi
  draftLlm: string;
  setDraftLlm: (id: string) => void;
  llms: Llm[];
  mount: (scroller: HTMLDivElement) => void;
  running: boolean;
  waiting: boolean;
  attachments: Attachment[];
  setAttachments: (f: (a: Attachment[]) => Attachment[]) => void;
  onSend: (prompt: string, display: any, files: { path: string; name: string; mime?: string }[]) => void;
  onStop: () => void;
}) {
  const { conv, attachments, setAttachments } = props;
  const scroller = useRef<HTMLDivElement>(null);
  const input = useRef<HTMLTextAreaElement>(null);
  const [text, setText] = useState('');

  useLayoutEffect(() => { props.mount(scroller.current!); }, [conv?.id ?? '__draft__']);
  useEffect(() => { input.current?.focus(); }, [conv?.id]);
  useEffect(() => {
    const el = input.current!;
    el.style.height = 'auto';
    el.style.height = `${Math.min(el.scrollHeight, 240)}px`;
  }, [text]);

  const addPaths = async (paths: string[]) => {
    const info = await api.fileInfo(paths);
    setAttachments((a) => [...a, ...info.filter((f) => !f.isDir).map((f) => ({
      id: Math.random().toString(36).slice(2), type: 'file' as const, path: f.path, name: baseName(f.path), size: f.size,
      isImage: isImagePath(f.path), preview: isImagePath(f.path) ? assetUrl(f.path) : undefined,
    }))]);
  };
  const pick = async () => {
    const r = await open({ multiple: true, title: 'Đính kèm tệp' });
    if (r) addPaths(Array.isArray(r) ? r : [r]);
  };
  const onPaste = async (e: React.ClipboardEvent) => {
    const files = [...e.clipboardData.files];
    if (!files.length) return;
    e.preventDefault();
    for (const f of files) {
      const p = await api.saveAttachment(props.path, f.name || 'anh-dan.png', await toBase64(f));
      await addPaths([p]);
    }
  };

  const send = () => {
    const t = text.trim();
    if (props.running || (!t && !attachments.length)) return;
    const files = attachments.filter((a) => a.type === 'file') as Extract<Attachment, { type: 'file' }>[];
    const regions = attachments.filter((a) => a.type === 'region' && (a as any).path) as any[];
    const prompt = composePrompt(t, attachments);
    const display = {
      text: t,
      attachments: [
        ...attachments.filter((a) => a.type !== 'file').map((a: any) => ({ where: whereText(a), text: a.text, url: a.path || null })),
        ...files.filter((f) => !f.isImage).map((f) => ({ kind: 'file', name: f.name, url: f.path })),
      ],
      images: files.filter((f) => f.isImage).map((f) => f.path),
    };
    props.onSend(prompt, display, [
      ...files.map((f) => ({ path: f.path, name: f.name })),
      ...regions.map((r) => ({ path: r.path, name: baseName(r.path), mime: 'image/png' })),
    ]);
    setText('');
    setAttachments(() => []);
  };

  const usable = props.llms.filter((l) => l.supported && l.available);
  const llmId = conv ? conv.llm : props.draftLlm;
  const locked = !!conv; // đổi LLM giữa chừng sẽ mất phiên của CLI cũ

  return (
    <div className="chat" data-drop="chat">
      <div className="messages" ref={scroller} />
      <div className="composer-wrap">
        <div className="composer">
          {attachments.length > 0 && (
            <div className="attachments">
              {attachments.map((a: any) => (
                <div key={a.id} className={`chip ${a.type === 'file' ? 'file' : ''}`}>
                  {a.type === 'file'
                    ? (a.preview ? <img src={a.preview} alt="" /> : <span className="file-ic"><IFile /></span>)
                    : a.url ? <img src={a.url} alt="" /> : null}
                  <div className="chip-main">
                    {a.type === 'file'
                      ? <><div className="chip-name">{a.name}</div><div className="chip-where">{fmtSize(a.size)}</div></>
                      : <><div className="chip-where">{(a.type === 'region' ? 'Vùng khoanh · ' : 'Đoạn bôi đen · ') + whereText(a)}</div><div className="chip-text" title={a.text}>{a.text || '(không có chữ, chỉ có hình)'}</div></>}
                  </div>
                  <button title="Bỏ" onClick={() => setAttachments((x) => x.filter((y) => y.id !== a.id))}><IClose size={12} /></button>
                </div>
              ))}
            </div>
          )}
          <textarea
            id="composer-input"
            ref={input}
            className="composer-input"
            rows={1}
            value={text}
            placeholder={`Nhắn cho ${llmName(llmId)}…`}
            onChange={(e) => setText(e.target.value)}
            onPaste={onPaste}
            onKeyDown={(e) => { if (e.key === 'Enter' && !e.shiftKey && !e.nativeEvent.isComposing) { e.preventDefault(); send(); } }}
          />
          <div className="composer-row">
            <button className="icon-btn attach-btn" title="Đính kèm tệp (hoặc kéo thả, dán ảnh)" onClick={pick}><IClip /></button>
            {locked
              ? <span className="llm-tag" title="Mỗi hội thoại gắn với một LLM">{llmName(llmId)}</span>
              : (
                <select className="llm-select" value={llmId} onChange={(e) => props.setDraftLlm(e.target.value)} title="LLM cho hội thoại này">
                  {usable.map((l) => <option key={l.id} value={l.id}>{l.name}</option>)}
                </select>
              )}
            <span className="chat-status">{props.waiting ? 'Đang chờ bạn cho phép…' : props.running ? `${llmName(llmId)} đang làm…` : ''}</span>
            {props.running
              ? <button className="round stop" title="Dừng" onClick={props.onStop}><span /></button>
              : (
                <button className="round send" title="Gửi (Enter)" onClick={send}>
                  <svg viewBox="0 0 20 20" width="16" height="16"><path d="M10 16V4M4.5 9.5 10 4l5.5 5.5" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" /></svg>
                </button>
              )}
          </div>
        </div>
        <div className="hint">Bôi đen trên PDF rồi <kbd>⌘L</kbd> để đưa vào chat · <kbd>R</kbd> để khoanh vùng · kéo thả tệp vào đây</div>
      </div>
    </div>
  );
}
