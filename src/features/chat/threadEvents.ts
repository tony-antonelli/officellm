import type { ChatEvent } from '../../shared/types';

export interface ThreadView {
  setBusy(on: boolean): void;
  textStart(): void;
  textDelta(t: string): void;
  endText(): void;
  thinkingStart(): void;
  thinkingDelta(t: string): void;
  thinkingEnd(): void;
  thinking(t: string): void;
  assistant(t: string): void;
  tool(id: string, name: string, input: any): void;
  toolResult(id: string, text: string, isError: boolean, images: string[]): void;
  permission(req: { id: string; tool_name: string; input: any; description: string }, answer: (b: 'allow' | 'deny', always: boolean) => void): void;
  permissionResolved(id: string, behavior: string, always: boolean): void;
  planFinish(): void;
  meta(t: string): void;
  error(t: string): void;
}

export type Answer = (id: string, behavior: 'allow' | 'deny', always: boolean) => void;

export function drawEvent(t: ThreadView, ev: ChatEvent, answer: Answer) {
  switch (ev.k) {
    case 'start': t.setBusy(true); break;
    case 'text_start': t.textStart(); break;
    case 'text_delta': t.textDelta(ev.text); break;
    case 'text_end': t.endText(); break;
    case 'thinking_start': t.thinkingStart(); break;
    case 'thinking_delta': t.thinkingDelta(ev.text); break;
    case 'thinking_end': t.thinkingEnd(); break;
    case 'thinking': t.thinking(ev.text); break;
    case 'assistant': t.assistant(ev.text); break;
    case 'tool': t.tool(ev.id, ev.name, ev.input); break;
    case 'tool_result': t.toolResult(ev.id, ev.text, ev.isError, ev.images || []); break;
    case 'permission':
      t.permission({ id: ev.id, tool_name: ev.tool, input: ev.input, description: ev.description || '' }, (b, always) => answer(ev.id, b, always));
      break;
    case 'permission_resolved': t.permissionResolved(ev.id, ev.behavior, ev.always); break;
    case 'meta': t.endText(); t.planFinish(); if (ev.text) t.meta(ev.text); break;
    case 'error': t.error(ev.text); break;
    case 'end':
      t.endText(); t.setBusy(false);
      if (ev.stderr) t.error(ev.stderr);
      break;
    case 'session': break;
    case 'usage': break;
  }
}

export function editedText(input: any): string {
  const parts: string[] = [];
  if (typeof input?.new_string === 'string') parts.push(input.new_string);
  if (Array.isArray(input?.edits)) for (const e of input.edits) if (typeof e?.new_string === 'string') parts.push(e.new_string);
  if (Array.isArray(input?.changes)) for (const c of input.changes) if (typeof c?.diff === 'string') parts.push(c.diff.split('\n').filter((l: string) => l.startsWith('+') && !l.startsWith('+++')).map((l: string) => l.slice(1)).join('\n'));
  return parts.join('\n');
}

export function editsProjectSource(projectDir: string, name: string, input: any) {
  if (!/^(Edit|MultiEdit|Write|NotebookEdit)$/.test(name)) return false;
  const files: string[] = input?.changes ? input.changes.map((c: any) => c.path) : [input?.file_path || input?.notebook_path || ''];
  return files.some((f) => f && f.startsWith(projectDir) && !f.includes('/.officellm/') && !f.endsWith('AGENTS.md'));
}
