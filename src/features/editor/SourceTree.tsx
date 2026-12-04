import { baseName } from '../../shared/format';
import { useT } from '../../shared/i18n';
import { ICode } from '../../shared/ui/Icons';
import { PanelSection } from '../../shared/ui/Panel';
import type { SourceState } from './SourceView';

export default function SourceTree({ s, active, onOpen }: {
  s: SourceState; active: boolean; onOpen: (file: string, line?: number) => void;
}) {
  const e = useT().editor;
  const minLevel = s.heads.reduce((a, h) => Math.min(a, h.level), 9);
  const current = s.heads.reduce<number | null>((cur, h) => (h.line <= s.line ? h.line : cur), null);
  return (
    <>
      <PanelSection label={e.files} count={s.files.length}>
        {s.loaded && !s.files.length && <li className="panel-empty">{e.noFiles}</li>}
        {s.files.map((f) => {
          const dir = f.includes('/') ? f.slice(0, f.lastIndexOf('/') + 1) : '';
          return (
            <li key={f}>
              <button className={`prow src-prow ${active && f === s.file ? 'active' : ''}`} title={f} onClick={() => onOpen(f)}>
                <span className="prow-ic"><ICode size={14} /></span>
                <span className="prow-label grow">{dir && <span className="src-file-dir">{dir}</span>}{baseName(f)}</span>
                {f === s.main && <span className="src-mainmark" title={e.main}>main</span>}
              </button>
            </li>
          );
        })}
      </PanelSection>
      {s.file && (
        <PanelSection label={e.outline} count={s.heads.length}>
          {!s.heads.length && <li className="panel-empty">{e.noOutline}</li>}
          {s.heads.map((h) => (
            <li key={`${h.line}-${h.title}`}>
              <button
                className={`src-head lvl-${Math.min(h.level - minLevel, 3)} ${active && h.line === current ? 'current' : ''}`}
                style={{ paddingLeft: 12 + Math.min(h.level - minLevel, 3) * 14 }}
                title={h.title} onClick={() => onOpen(s.file!, h.line)}
              >
                <span className="ellipsis">{h.title || '…'}</span>
              </button>
            </li>
          ))}
        </PanelSection>
      )}
    </>
  );
}
