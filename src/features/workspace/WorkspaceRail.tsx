import { revealItemInDir } from '@tauri-apps/plugin-opener';
import type { ReactNode } from 'react';
import type { Llm, Manifest } from '../../shared/types';
import { useT } from '../../shared/i18n';
import HelpMenu from '../../shared/ui/HelpMenu';
import { RailGroup, RailPopover, RailSpace, SettingsButton, type RailBadge } from '../../shared/ui/Frame';
import { IHome, IReveal } from '../../shared/ui/Icons';
import { RBook, RCap, RChat, REdit, RImage, RPuzzle, RSparkles, RUsers } from '../../shared/ui/RailIcons';
import LlmStatus from '../../shared/ui/LlmStatus';
import type { Mode } from './ProjectPanel';
import { IS_WEB } from '../../shared/platform';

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
  collab?: { open: boolean; onToggle: () => void };
  learn?: boolean;
  onStudy?: () => void;
}) {
  const { m, current } = props;
  const t = useT();
  const initial = (m.name.trim()[0] || 'D').toUpperCase();
  const library: [Library, string, string, ReactNode, number][] = [
    ['truth', t.rail.knowledge, t.library.truth, <RBook />, m.truth.length],
    ['resources', t.rail.resources, t.library.resources, <RImage />, m.resources.length],
    ['skills', t.skills.title, t.skills.title, <RSparkles />, 0],
    ['plugins', t.plugins.title, t.plugins.title, <RPuzzle />, 0],
  ];
  return (
    <>
      <RailGroup kind="top">
        {IS_WEB ? (
          <button className="rail-tile" data-tip={t.rail.backHome} aria-label={t.rail.backHome} onClick={props.onHome}><IHome size={16} /></button>
        ) : <RailPopover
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
        </RailPopover>}
      </RailGroup>
      <RailGroup kind="spaces">
        <RailSpace
          label={t.rail.chat} tip={t.rail.modeTip(t.rail.chat, props.panelOpen && current === 'chat')}
          icon={<RChat />} active={current === 'chat'} badge={props.chatBadge} onClick={() => props.onMode('chat')}
        />
        <RailSpace
          label={t.rail.source} tip={t.rail.modeTip(t.rail.source, props.panelOpen && current === 'source')}
          icon={<REdit />} active={current === 'source'} onClick={() => props.onMode('source')}
        />
        {props.learn && props.onStudy && (
          <RailSpace
            label={t.study.title} tip={t.study.railTip}
            icon={<RCap />} active={current === 'study'} onClick={props.onStudy}
          />
        )}
        {props.collab && !props.learn && (
          <RailSpace
            label={t.rail.collab} tip={t.collab.title}
            icon={<RUsers />} active={props.collab.open} onClick={props.collab.onToggle}
          />
        )}
        {!props.learn && <span className="rail-sep" aria-hidden="true" />}
        {!props.learn && library.map(([kind, label, tip, icon, n]) => (
          <RailSpace
            key={kind} label={label} tip={n ? `${tip} · ${n}` : tip} icon={icon}
            active={current === kind} onClick={() => props.onLibrary(kind)}
          />
        ))}
      </RailGroup>
      <RailGroup kind="end">
        <HelpMenu />
        <SettingsButton />
      </RailGroup>
    </>
  );
}
