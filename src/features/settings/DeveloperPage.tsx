import { revealItemInDir } from '@tauri-apps/plugin-opener';
import { useEffect, useState } from 'react';
import { devApi } from '../../shared/api/client';
import { useT } from '../../shared/i18n';
import type { ErrorEntry } from '../../shared/types';
import { ICopy, IRefresh, IReveal, ITrash } from '../../shared/ui/Icons';

const stamp = (ms: number) => new Date(ms).toLocaleString();

const asText = (list: ErrorEntry[]) => list
  .map((e) => [
    `[${new Date(e.at).toISOString()}] ${e.source} · ${e.message}${e.count > 1 ? ` (x${e.count}, last ${new Date(e.last).toISOString()})` : ''}`,
    `OfficeLLM ${e.version} · ${e.os}`,
    e.detail,
  ].filter(Boolean).join('\n'))
  .join('\n\n');

export default function DeveloperPage() {
  const s = useT().settings;
  const [list, setList] = useState<ErrorEntry[]>([]);
  const [file, setFile] = useState<string | null>(null);
  const [open, setOpen] = useState<number | null>(null);
  const [copied, setCopied] = useState(false);
  const load = () => devApi.errors().then(setList).catch(() => setList([]));
  useEffect(() => {
    void load();
    devApi.file().then(setFile).catch(() => setFile(null));
  }, []);
  const copy = async () => {
    await navigator.clipboard.writeText(asText(list));
    setCopied(true);
    window.setTimeout(() => setCopied(false), 1500);
  };
  const clear = async () => {
    await devApi.clear();
    setOpen(null);
    void load();
  };
  return (
    <section className="st-section">
      <div className="dev-actions">
        <button className="btn ghost sm" onClick={() => void load()}><IRefresh size={13} /> {s.devRefresh}</button>
        <button className="btn ghost sm" disabled={!list.length} onClick={() => void copy()}><ICopy size={13} /> {copied ? s.devCopied : s.devCopy}</button>
        {file && <button className="btn ghost sm" title={file} onClick={() => void revealItemInDir(file).catch(() => {})}><IReveal size={13} /> {s.devFile}</button>}
        <button className="btn ghost sm danger" disabled={!list.length} onClick={() => void clear()}><ITrash size={13} /> {s.devClear}</button>
      </div>
      {!list.length ? (
        <div className="st-card"><p className="st-empty">{s.devEmpty}</p></div>
      ) : (
        <div className="st-card dev-list">
          {list.map((e, i) => (
            <div key={`${e.at}-${i}`} className={`dev-item ${open === i ? 'open' : ''}`}>
              <button type="button" className="dev-head" onClick={() => setOpen(open === i ? null : i)}>
                <span className="dev-source mono">{e.source}</span>
                <span className="dev-message">{e.message}</span>
                {e.count > 1 && <span className="dev-count">{s.devTimes(e.count)}</span>}
                <span className="dev-time">{stamp(e.last)}</span>
              </button>
              {open === i && (
                <pre className="dev-detail">{[`${s.devDetail}: OfficeLLM ${e.version} · ${e.os} · ${stamp(e.at)}`, e.detail].filter(Boolean).join('\n')}</pre>
              )}
            </div>
          ))}
        </div>
      )}
    </section>
  );
}
