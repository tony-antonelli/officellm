const MAX_TEXT = 20_000;
const MAX_IMAGE = 400_000;

export class Parser {
  block = '';
  streamedText = false;
  streamedThinking = false;
  text = '';

  line(o) {
    const s = (v) => (typeof v === 'string' ? v : '');
    switch (o.type) {
      case 'system':
        return o.subtype === 'init' && o.session_id ? [{ k: 'session', id: o.session_id }] : [];
      case 'stream_event':
        return this.stream(o.event ?? {});
      case 'assistant': {
        const out = [];
        for (const c of o.message?.content ?? []) {
          if (c.type === 'tool_use') out.push({ k: 'tool', id: s(c.id), name: s(c.name), input: c.input ?? {} });
          else if ((c.type === 'thinking' || c.type === 'redacted_thinking') && !this.streamedThinking) out.push({ k: 'thinking', text: s(c.thinking) });
          else if (c.type === 'text' && !this.streamedText) out.push({ k: 'assistant', text: s(c.text) });
        }
        this.streamedText = false;
        this.streamedThinking = false;
        return out;
      }
      case 'user':
        return (Array.isArray(o.message?.content) ? o.message.content : []).filter((c) => c.type === 'tool_result').map(toolResult);
      case 'result': {
        const u = o.usage ?? {};
        const n = (k) => Number(u[k] ?? 0);
        const usage = { input: n('input_tokens') + n('cache_read_input_tokens') + n('cache_creation_input_tokens'), cacheRead: n('cache_read_input_tokens'), cacheWrite: n('cache_creation_input_tokens'), output: n('output_tokens') };
        const parts = [];
        if (typeof o.duration_ms === 'number') parts.push(`${Math.round(o.duration_ms / 1000)} s`);
        if (usage.input || usage.output) parts.push(`${usage.input.toLocaleString('en')} in · ${usage.output.toLocaleString('en')} out`);
        const out = [{ k: 'meta', text: parts.join(' · ') }];
        if (usage.input || usage.output) out.push({ k: 'usage', ...usage });
        if (o.is_error) out.push({ k: 'error', text: s(o.result) || 'Error' });
        if (o.session_id) out.push({ k: 'session', id: o.session_id });
        return out;
      }
      default:
        return [];
    }
  }

  stream(e) {
    switch (e.type) {
      case 'content_block_start':
        this.block = e.content_block?.type ?? '';
        if (this.block === 'text') { this.streamedText = true; return [{ k: 'text_start' }]; }
        if (this.block.includes('thinking')) { this.streamedThinking = true; return [{ k: 'thinking_start' }]; }
        return [];
      case 'content_block_delta': {
        const d = e.delta ?? {};
        if (d.type === 'text_delta') return [{ k: 'text_delta', text: d.text ?? '' }];
        if (d.type === 'thinking_delta') return [{ k: 'thinking_delta', text: d.thinking ?? '' }];
        return [];
      }
      case 'content_block_stop': {
        const b = this.block;
        this.block = '';
        if (b === 'text') return [{ k: 'text_end' }];
        if (b.includes('thinking')) return [{ k: 'thinking_end' }];
        return [];
      }
      default:
        return [];
    }
  }
}

function toolResult(c) {
  const parts = typeof c.content === 'string' ? [{ type: 'text', text: c.content }] : Array.isArray(c.content) ? c.content : [];
  const text = parts.filter((p) => p.type === 'text').map((p) => p.text ?? '').join('\n');
  const images = parts
    .filter((p) => p.type === 'image' && p.source?.data)
    .map((p) => `data:${p.source.media_type ?? 'image/png'};base64,${p.source.data}`)
    .filter((u) => u.length < MAX_IMAGE);
  return { k: 'tool_result', id: c.tool_use_id ?? '', text: text.length > MAX_TEXT ? `${text.slice(0, MAX_TEXT)}…` : text, isError: !!c.is_error, images };
}
