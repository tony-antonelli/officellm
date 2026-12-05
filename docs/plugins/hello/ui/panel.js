const pending = new Map();
let seq = 0;

const call = (msg) => new Promise((resolve) => {
  const id = String(++seq);
  pending.set(id, resolve);
  parent.postMessage({ officellm: 1, id, ...msg }, '*');
});

addEventListener('message', (e) => {
  const m = e.data;
  if (!m || m.officellm !== 1) return;
  if (m.type === 'context') {
    document.getElementById('where').textContent = m.project ? `Project: ${m.project}` : 'No project open';
  }
  if (m.type === 'result' && pending.has(m.id)) {
    pending.get(m.id)(m);
    pending.delete(m.id);
  }
});

document.getElementById('run').onclick = async () => {
  const r = await call({ type: 'run', command: 'info' });
  document.getElementById('out').textContent = r.ok ? (r.result?.stdout ?? '') : String(r.error ?? 'Error');
};

document.getElementById('ask').onclick = () => call({ type: 'prompt', text: 'Write a short greeting for whoever opens this project.' });
