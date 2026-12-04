// Lời gọi xuống lõi Rust và các kiểu dữ liệu dùng chung.
import { invoke } from '@tauri-apps/api/core';

export type Truth = { id: string; path: string; kind: 'file' | 'folder'; description: string; added: number };
export type Resource = { id: string; kind: 'image' | 'link' | 'file'; path: string; url: string; title: string; description: string; added: number };
export type Conversation = {
  id: string; title: string; purpose: string; llm: string; sessionId: string;
  created: number; updated: number; pinned: boolean; archived: boolean; last: string;
};
export type Manifest = {
  version: number; id: string; name: string; kind: string; llm: string; template: string; main: string; created: number;
  truth: Truth[]; resources: Resource[]; conversations: Conversation[];
};
export type Recent = { path: string; name: string; kind: string; llm: string; opened: number; exists: boolean; hasPdf: boolean };
export type Template = { id: string; name: string; description: string; kind: string; main: string };
export type Llm = { id: string; name: string; available: boolean; supported: boolean; path: string; version: string; hint: string };
export type BuildState = {
  project: string; status: 'idle' | 'building' | 'ok' | 'error'; version: number; errors: string[]; log: string;
  startedAt: number; finishedAt: number; durationMs: number; reason: string;
};
export type FileRef = { path: string; name: string; mime?: string };

export type Op =
  | { op: 'rename'; name: string }
  | { op: 'setLlm'; llm: string }
  | { op: 'addTruth'; paths: string[]; description: string }
  | { op: 'updateTruth'; id: string; description: string }
  | { op: 'removeTruth'; id: string }
  | { op: 'addResourceFiles'; paths: string[]; title: string; description: string }
  | { op: 'addResourceLink'; url: string; title: string; description: string }
  | { op: 'updateResource'; id: string; title: string; description: string }
  | { op: 'removeResource'; id: string }
  | { op: 'updateConversation'; id: string; title?: string; pinned?: boolean; archived?: boolean }
  | { op: 'deleteConversation'; id: string };

export const api = {
  listRecent: () => invoke<Recent[]>('list_recent'),
  removeRecent: (path: string) => invoke<void>('remove_recent', { path }),
  listTemplates: () => invoke<Template[]>('list_templates'),
  defaultParentDir: () => invoke<string>('default_parent_dir'),
  createProject: (a: { name: string; parent: string; llm: string; template: string; kind: string }) =>
    invoke<{ path: string; manifest: Manifest }>('create_project', a),
  openProject: (path: string) => invoke<Manifest>('open_project', { path }),
  op: (path: string, op: Op) => invoke<Manifest>('project_op', { path, op }),
  createConversation: (path: string, llm: string, purpose: string) => invoke<Conversation>('create_conversation', { path, llm, purpose }),
  readHistory: (path: string, conv: string) => invoke<any[]>('read_history', { path, conv }),
  readPdf: (path: string) => invoke<ArrayBuffer>('read_pdf', { path }),
  readTexFiles: (path: string) => invoke<{ file: string; text: string }[]>('read_tex_files', { path }),
  saveAttachment: (path: string, name: string, base64: string) => invoke<string>('save_attachment', { path, name, base64 }),
  exportPdf: (path: string, dest: string) => invoke<void>('export_pdf', { path, dest }),
  fileInfo: (paths: string[]) => invoke<{ path: string; isDir: boolean; size: number }[]>('file_info', { paths }),
  watch: (path: string) => invoke<BuildState>('watch_project', { path }),
  unwatch: (path: string) => invoke<void>('unwatch_project', { path }),
  buildNow: (path: string) => invoke<void>('build_now', { path }),
  detectLlms: () => invoke<Llm[]>('detect_llms'),
  chatSend: (a: { path: string; conv: string; prompt: string; files: FileRef[]; display: any }) => invoke<void>('chat_send', a),
  chatPermission: (a: { conv: string; id: string; behavior: 'allow' | 'deny'; always: boolean }) => invoke<void>('chat_permission', a),
  chatStop: (conv: string) => invoke<void>('chat_stop', { conv }),
  chatRunning: () => invoke<string[]>('chat_running'),
};

export const llmName = (id: string) => ({ claude: 'Claude', codex: 'Codex', gemini: 'Gemini' } as Record<string, string>)[id] || id;
export const baseName = (p: string) => p.replace(/\/+$/, '').split('/').pop() || p;
export const timeAgo = (t: number) => {
  const s = (Date.now() - t) / 1000;
  if (s < 60) return 'vừa xong';
  if (s < 3600) return `${Math.floor(s / 60)} phút trước`;
  if (s < 86400) return `${Math.floor(s / 3600)} giờ trước`;
  if (s < 86400 * 7) return `${Math.floor(s / 86400)} ngày trước`;
  return new Date(t).toLocaleDateString('vi-VN');
};
export const toBase64 = async (blob: Blob) => {
  const buf = new Uint8Array(await blob.arrayBuffer());
  let s = '';
  for (let i = 0; i < buf.length; i += 0x8000) s += String.fromCharCode(...buf.subarray(i, i + 0x8000));
  return btoa(s);
};
