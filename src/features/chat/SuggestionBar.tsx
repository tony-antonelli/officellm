import { useEffect, useState } from 'react';
import { pluginsApi, projectsApi, skillsApi } from '../../shared/api/client';
import { useT } from '../../shared/i18n';
import type { Suggestion } from '../../shared/types';
import { IClose, ISpark } from '../../shared/ui/Icons';
import './suggestions.css';

const key = (s: Suggestion) => `${s.kind}:${s.id}`;

export default function SuggestionBar({ path }: { path: string }) {
  const t = useT().suggest;
  const [items, setItems] = useState<Suggestion[]>([]);
  const [finding, setFinding] = useState(false);
  const [failed, setFailed] = useState('');
  const [busy, setBusy] = useState('');

  const load = (refresh: boolean) => {
    let live = true;
    const slow = window.setTimeout(() => { if (live) setFinding(true); }, 400);
    setFailed('');
    projectsApi.suggest(path, refresh)
      .then((list) => { if (live) setItems(list); })
      .catch((e) => { if (live) setFailed(String(e)); })
      .finally(() => { live = false; window.clearTimeout(slow); setFinding(false); });
    return () => { live = false; window.clearTimeout(slow); };
  };
  useEffect(() => load(false), [path]);

  const drop = async (s: Suggestion) => {
    setItems((list) => list.filter((x) => key(x) !== key(s)));
    await projectsApi.apply(path, { op: 'dismissSuggestion', kind: s.kind, id: s.id }).catch(() => {});
  };
  const install = async (s: Suggestion) => {
    setBusy(key(s));
    try {
      if (s.kind === 'plugin') await pluginsApi.install(s.id, 'project', path);
      else await skillsApi.install(s.id, 'project', path);
      await drop(s);
    } catch (e) {
      setFailed(String(e));
    } finally {
      setBusy('');
    }
  };

  if (finding) {
    return (
      <div className="sg-bar">
        <span className="sg-note"><span className="spinner sm" /> {t.finding}</span>
      </div>
    );
  }
  if (!items.length && !failed) return null;
  return (
    <div className="sg-bar" aria-label={t.title}>
      {items.map((s) => (
        <div key={key(s)} className="sg-chip" title={s.reason === 'template' ? t.template : s.reason || undefined}>
          <ISpark size={13} />
          <span className="sg-kind">{s.kind === 'plugin' ? t.plugin : t.skill}</span>
          <span className="sg-title">{s.title}</span>
          <button className="sg-install" disabled={!!busy} onClick={() => void install(s)}>
            {busy === key(s) ? t.installing : t.install}
          </button>
          <button className="sg-dismiss" disabled={!!busy} onClick={() => void drop(s)} aria-label={t.dismiss} title={t.dismiss}>
            <IClose size={11} />
          </button>
        </div>
      ))}
      {failed && (
        <span className="sg-note err" title={failed}>
          {t.failed} · <button className="sg-retry" onClick={() => load(true)}>{t.retry}</button>
        </span>
      )}
    </div>
  );
}
