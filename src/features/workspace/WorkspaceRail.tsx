import { revealItemInDir } from '@tauri-apps/plugin-opener';
import type { ReactNode } from 'react';
import type { Llm, Manifest } from '../../shared/types';
import { useT } from '../../shared/i18n';
import { RailGroup, RailPopover, RailSpace, SettingsButton, type RailBadge } from '../../shared/ui/Frame';
import { IChat, ICode, IHome, IImage, IPlug, IReveal, ISkill, ITruth } from '../../shared/ui/Icons';
import LlmStatus from '../../shared/ui/LlmStatus';
import type { Mode } from './ProjectPanel';

export type Library = 'truth' | 'resources' | 'skills' | 'plugins';

export default function WorkspaceRail(props: {
  path: string;
  m: Manifest;
  llms: Llm[];
  chatBadge?: RailBadge;
  panelOpen: boolean;
  current: string;
  onHome: () => void;
  onMode: (mode: Mode) => void;
  onLibrary: (kind: Library) => void;
}) {
  const { m, current } = props;
  const t = useT();
  const initial = (m.name.trim()[0] || 'D').toUpperCase();
  const library: [Library, string, string, ReactNode, number][] = [
    ['truth', t.rail.knowledge, t.library.truth, <ITruth />, m.truth.length],
    ['resources', t.rail.resources, t.library.resources, <IImage />, m.resources.length],
    ['skills', t.skills.title, t.skills.title, <ISkill />, 0],
    ['plugins', t.plugins.title, t.plugins.title, <IPlug />, 0],
  ];
  return (
    <>
      <RailGroup kind="top">
        <RailPopover
          align="top"
          trigger={(open, toggle) => (
            <button className="rail-tile" data-tip={m.name} aria-expanded={open} onClick={toggle}>{initial}</button>
          )}
        >
          {(close) => (
            <>
              <div className="rail-menu-head ellipsis" title={props.path}>{m.name}</div>
              <button onClick={() => { close(); revealItemInDir(`${props.path}/officellm.json`); }}><IReveal size={14} /> {t.rail.revealProject}</button>
              <button onClick={() => { close(); props.onHome(); }}><IHome size={14} /> {t.rail.backHome}</button>
            </>
          )}
        </RailPopover>
      </RailGroup>
      <RailGroup kind="spaces">
        <RailSpace
          label={t.rail.chat} tip={t.rail.modeTip(t.rail.chat, props.panelOpen && current === 'chat')}
          icon={<IChat />} active={current === 'chat'} badge={props.chatBadge} onClick={() => props.onMode('chat')}
        />
        <RailSpace
          label={t.rail.source} tip={t.rail.modeTip(t.rail.source, props.panelOpen && current === 'source')}
          icon={<ICode />} active={current === 'source'} onClick={() => props.onMode('source')}
        />
        <span className="rail-sep" aria-hidden="true" />
        {library.map(([kind, label, tip, icon, n]) => (
          <RailSpace
            key={kind} label={label} tip={n ? `${tip} · ${n}` : tip} icon={icon}
            active={current === kind} onClick={() => props.onLibrary(kind)}
          />
        ))}
      </RailGroup>
      <RailGroup kind="end">
        <SettingsButton />
        <LlmStatus llms={props.llms} />
      </RailGroup>
    </>
  );
}
