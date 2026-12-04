import { ask } from '@tauri-apps/plugin-dialog';
import { useEffect, useMemo, useRef, useState } from 'react';
import { historyApi } from '../../shared/api/client';
import { getT, useT, type Dict } from '../../shared/i18n';
import type { BuildState, ChangedFile, FileDiff, Manifest, Origin, VersionSummary } from '../../shared/types';
import { IBack, IDoc, IFile, IHistory, IRestore, ISave } from '../../shared/ui/Icons';

const TONE: Record<Origin, string> = {
  manual: 'manual', before_ai: 'plain', after_ai: 'ai', auto: 'plain', before_restore: 'plain', restore: 'restore', before_sync: 'plain', sync: 'sync',
};

const origin = (t: Dict, o: Origin) => ({ text: t.history.origin[o], tone: TONE[o] });

const hhmm = (at: number) => new Date(at).toLocaleTimeString(getT().locale, { hour: '2-digit', minute: '2-digit' });
const full = (at: number) => new Date(at).toLocaleString(getT().locale, { hour: '2-digit', minute: '2-digit', day: '2-digit', month: '2-digit', year: 'numeric' });

const dayLabel = (t: Dict, at: number) => {
  const d = new Date(at);
  const today = new Date();
  const start = (x: Date) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
  const diff = Math.round((start(today) - start(d)) / 86400000);
  if (diff === 0) return t.time.today;
  if (diff === 1) return t.time.yesterday;
  return d.toLocaleDateString(t.locale, { weekday: 'long', day: '2-digit', month: '2-digit', year: 'numeric' });
};

const stats = (t: Dict, v: VersionSummary) => {
  const { added, modified, removed } = v.changes;
  const s = t.history.stats;
  const parts = [modified && s.modified(modified), added && s.added(added), removed && s.removed(removed)].filter(Boolean);
  return parts.length ? parts.join(' · ') : s.none;
};

const errText = (e: unknown) => String((e as { message?: string })?.message ?? e);

export default function HistoryView({ path, m, build, busy, onError }: {
  path: string; m: Manifest; build: BuildState | null; busy: boolean; onError: (msg: string) => void;
}) {
  const t = useT();
  const [versions, setVersions] = useState<VersionSummary[] | null>(null);
  const [selected, setSelected] = useState<string | null>(null);
  const [naming, setNaming] = useState<string | null>(null);
  const [working, setWorking] = useState(false);
  const nameInput = useRef<HTMLInputElement>(null);

  const refresh = () => historyApi.list(path).then(setVersions).catch((e) => onError(errText(e)));

  useEffect(() => { refresh(); }, [path, build?.version, busy]);
  useEffect(() => { if (naming !== null) nameInput.current?.focus(); }, [naming !== null]);

  const convTitle = (id: string | null) => (id ? m.conversations.find((c) => c.id === id)?.title ?? '' : '');

  const groups = useMemo(() => {
    const out: { day: string; items: VersionSummary[] }[] = [];
    for (const v of versions ?? []) {
      const day = dayLabel(t, v.at);
      if (out.length && out[out.length - 1].day === day) out[out.length - 1].items.push(v);
      else out.push({ day, items: [v] });
    }
    return out;
  }, [versions, t]);

  const save = async () => {
    if (naming === null) return;
    setWorking(true);
    try {
      await historyApi.checkpoint(path, naming.trim() || t.history.manualDefault);
      setNaming(null);
      await refresh();
    } catch (e) {
      onError(errText(e));
    } finally {
      setWorking(false);
    }
  };

  const restore = async (v: VersionSummary, file?: string) => {
    const what = file ? t.history.confirmFile(file) : t.history.confirmProject;
    const ok = await ask(
      t.history.confirm(what, full(v.at)),
      { title: t.history.confirmTitle, kind: 'warning', okLabel: t.history.confirmOk, cancelLabel: t.common.cancel },
    );
    if (!ok) return;
    setWorking(true);
    try {
      await historyApi.restore(path, v.id, file);
      await refresh();
      if (!file) setSelected(null);
    } catch (e) {
      onError(errText(e));
    } finally {
      setWorking(false);
    }
  };

  const current = versions?.find((v) => v.id === selected);
  if (current) {
    return (
      <VersionDetail
        key={current.id} path={path} v={current} conv={convTitle(current.conv)} latest={versions?.[0]?.id === current.id}
        locked={busy || working} onBack={() => setSelected(null)} onRestore={restore} onError={onError}
      />
    );
  }

  return (
    <div className="lib hist">
      <div className="lib-head">
        <div>
          <h2><IHistory /> {t.history.title}</h2>
          <p>{t.history.intro}</p>
        </div>
        <div className="lib-actions">
          <button className="btn primary" disabled={working} onClick={() => setNaming('')}><ISave /> {t.history.save}</button>
        </div>
      </div>
      {naming !== null && (
        <form className="hist-name" onSubmit={(e) => { e.preventDefault(); save(); }}>
          <input
            ref={nameInput} value={naming} placeholder={t.history.namePlaceholder} maxLength={120}
            onChange={(e) => setNaming(e.target.value)} onKeyDown={(e) => { if (e.key === 'Escape') setNaming(null); }}
          />
          <button type="button" className="btn ghost sm" onClick={() => setNaming(null)}>{t.common.cancel}</button>
          <button type="submit" className="btn primary sm" disabled={working}>{t.history.saveButton}</button>
        </form>
      )}
      {busy && <div className="hist-note">{t.history.busy}</div>}
      {versions === null ? (
        <div className="muted hist-loading">{t.common.loading}</div>
      ) : versions.length === 0 ? (
        <div className="empty-state"><IHistory size={28} /><div>{t.history.empty}</div></div>
      ) : (
        groups.map((g) => (
          <section key={g.day} className="hist-day">
            <h3>{g.day}</h3>
            <ol className="hist-list">
              {g.items.map((v) => {
                const o = origin(t, v.origin);
                const conv = convTitle(v.conv);
                const isLatest = versions[0].id === v.id;
                return (
                  <li key={v.id}>
                    <button className="hist-row" onClick={() => setSelected(v.id)}>
                      <span className="hist-time">{hhmm(v.at)}</span>
                      <span className={`hist-dot ${o.tone}`} />
                      <span className="hist-main">
                        <span className="hist-title ellipsis">{v.label || o.text}</span>
                        <span className="hist-meta">
                          <span className={`hist-badge ${o.tone}`}>{o.text}</span>
                          {isLatest && <span className="hist-badge now">{t.history.latest}</span>}
                          {conv && <span className="ellipsis" title={conv}>{conv}</span>}
                          <span>{stats(t, v)}</span>
                          {v.hasPdf && <span className="hist-pdf" title={t.history.hasPdf}><IDoc size={12} /> PDF</span>}
                        </span>
                      </span>
                    </button>
                  </li>
                );
              })}
            </ol>
          </section>
        ))
      )}
    </div>
  );
}

function VersionDetail({ path, v, conv, latest, locked, onBack, onRestore, onError }: {
  path: string; v: VersionSummary; conv: string; latest: boolean; locked: boolean;
  onBack: () => void; onRestore: (v: VersionSummary, file?: string) => void; onError: (msg: string) => void;
}) {
  const t = useT();
  const [againstCurrent, setAgainstCurrent] = useState(false);
  const [files, setFiles] = useState<ChangedFile[] | null>(null);
  const [file, setFile] = useState<string | null>(null);
  const [diff, setDiff] = useState<FileDiff | null>(null);
  const o = origin(t, v.origin);

  useEffect(() => {
    let live = true;
    setFiles(null);
    historyApi.files(path, v.id, againstCurrent).then((f) => {
      if (!live) return;
      setFiles(f);
      setFile((cur) => (cur && f.some((x) => x.path === cur) ? cur : f[0]?.path ?? null));
    }).catch((e) => onError(errText(e)));
    return () => { live = false; };
  }, [path, v.id, againstCurrent, locked]);

  useEffect(() => {
    let live = true;
    setDiff(null);
    if (file) historyApi.diff(path, v.id, file, againstCurrent).then((d) => { if (live) setDiff(d); }).catch((e) => onError(errText(e)));
    return () => { live = false; };
  }, [path, v.id, file, againstCurrent, files]);

  const change = files?.find((f) => f.path === file)?.change;
  const sameAsNow = againstCurrent && files?.length === 0;

  return (
    <div className="lib hist">
      <button className="hist-back" onClick={onBack}><IBack size={14} /> {t.history.back}</button>
      <div className="hist-head">
        <div className="hist-head-main">
          <h2 className="ellipsis">{v.label || o.text}</h2>
          <div className="hist-meta">
            <span className={`hist-badge ${o.tone}`}>{o.text}</span>
            {latest && <span className="hist-badge now">{t.history.latest}</span>}
            <span>{full(v.at)}</span>
            {conv && <span className="ellipsis" title={conv}>· {conv}</span>}
          </div>
        </div>
        <div className="lib-actions">
          {v.hasPdf && <button className="btn" onClick={() => historyApi.openPdf(path, v.id).catch((e) => onError(errText(e)))}><IDoc /> {t.history.openPdf}</button>}
          <button className="btn primary" disabled={locked || sameAsNow} title={sameAsNow ? t.history.identical : undefined} onClick={() => onRestore(v)}>
            <IRestore /> {t.history.restore}
          </button>
        </div>
      </div>

      <div className="hist-tabs" role="tablist">
        <button role="tab" aria-selected={!againstCurrent} onClick={() => setAgainstCurrent(false)}>{t.history.tabChanges}</button>
        <button role="tab" aria-selected={againstCurrent} onClick={() => setAgainstCurrent(true)}>{t.history.tabCurrent}</button>
      </div>
      <p className="hist-hint">
        {againstCurrent ? t.history.hintCurrent : t.history.hintChanges}
      </p>

      {files === null ? (
        <div className="muted hist-loading">{t.history.comparing}</div>
      ) : files.length === 0 ? (
        <div className="empty-state"><IFile size={24} /><div>{againstCurrent ? t.history.sameAsCurrent : t.history.noChanges}</div></div>
      ) : (
        <>
          <ul className="hist-files">
            {files.map((f) => (
              <li key={f.path}>
                <button className={`hist-file ${f.path === file ? 'on' : ''}`} onClick={() => setFile(f.path)} title={`${f.path} · ${t.history.change[f.change]}`}>
                  <span className={`hist-mark ${f.change}`}>{t.history.mark[f.change]}</span>
                  <span className="ellipsis">{f.path}</span>
                </button>
              </li>
            ))}
          </ul>
          {file && (
            <div className="diff">
              <div className="diff-head">
                <span className="ellipsis" title={file}>{file}</span>
                {diff && !diff.binary && <span className="diff-count"><b className="add">+{diff.added}</b> <b className="del">−{diff.removed}</b></span>}
                <span className="grow" />
                <button
                  className="btn sm" disabled={locked}
                  title={againstCurrent && change === 'added' ? t.history.willDelete : undefined}
                  onClick={() => onRestore(v, file)}
                >
                  <IRestore size={14} /> {t.history.restoreFile}
                </button>
              </div>
              {!diff ? (
                <div className="muted diff-empty">{t.common.loading}</div>
              ) : diff.binary ? (
                <div className="muted diff-empty">{t.history.binary}</div>
              ) : diff.lines.length === 0 ? (
                <div className="muted diff-empty">{t.history.sameContent}</div>
              ) : (
                <div className="diff-body">
                  <table>
                    <tbody>
                      {diff.lines.map((l, i) => (l.kind === 'gap' ? (
                        <tr key={i} className="gap"><td colSpan={3}>⋯</td></tr>
                      ) : (
                        <tr key={i} className={l.kind}>
                          <td className="ln">{l.old ?? ''}</td>
                          <td className="ln">{l.new ?? ''}</td>
                          <td className="tx"><span className="sign">{l.kind === 'add' ? '+' : l.kind === 'del' ? '−' : ' '}</span>{l.text}</td>
                        </tr>
                      )))}
                    </tbody>
                  </table>
                </div>
              )}
            </div>
          )}
        </>
      )}
    </div>
  );
}
