import { RBot } from './RailIcons';
import { LlmIcon } from './LlmIcon';
import { useT, type Dict } from '../i18n';
import type { Llm } from '../types';
import { RailButton, RailPopover } from './Frame';
import { IS_WEB } from '../platform';

function version(l: Llm, t: Dict) {
  if (!l.supported) return t.llm.soon;
  if (!l.available) return t.llm.notInstalled;
  return l.version.match(/\d+\.\d+(\.\d+)?/)?.[0] || t.llm.installed;
}

export default function LlmStatus(props: { llms: Llm[]; labeled?: boolean; bar?: boolean }) {
  return IS_WEB ? null : <Status {...props} />;
}

function Status({ llms, labeled, bar }: { llms: Llm[]; labeled?: boolean; bar?: boolean }) {
  const t = useT();
  const ready = llms.some((l) => l.available && l.supported);
  const count = llms.filter((l) => l.available && l.supported).length;
  return (
    <RailPopover
      align={bar ? 'up' : 'bottom'}
      trigger={(open, toggle) => bar ? (
        <button type="button" className="sb-item sb-btn sb-llm" title={t.llm.title} aria-expanded={open} onClick={toggle}>
          <span className={`sb-llm-dot ${ready ? 'ok' : ''}`} />
          <RBot size={13} />
          {t.llm.short(count)}
        </button>
      ) : (
        <RailButton tip={t.llm.title} label={labeled ? t.llm.title : undefined} expanded={open} onClick={toggle}>
          <RBot />
          <span className={`rail-status ${ready ? 'ok' : ''}`} />
        </RailButton>
      )}
    >
      {() => (
        <>
          <div className="rail-menu-head">{t.llm.title}</div>
          {llms.length === 0 && <div className="rail-menu-note">{t.llm.detecting}</div>}
          {llms.map((l) => (
            <div key={l.id} className={`llm-row ${l.available ? 'ok' : ''}`} title={l.available ? `${l.path}\n${l.version}` : l.hint}>
              <span className="llm-dot" />
              <LlmIcon id={l.id} size={13} />
              <span className="llm-name">{l.name}</span>
              <span className="llm-ver">{version(l, t)}</span>
            </div>
          ))}
        </>
      )}
    </RailPopover>
  );
}
