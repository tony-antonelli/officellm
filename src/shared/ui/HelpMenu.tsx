import { useEffect, useState } from 'react';
import { getVersion } from '@tauri-apps/api/app';
import { openUrl } from '@tauri-apps/plugin-opener';
import { useT } from '../i18n';
import { feedbackUrl, GUIDE_URL, REPO_URL } from '../links';
import { IGithub } from './BrandIcons';
import { RailButton, RailPopover } from './Frame';
import { IBook, IChat, IHelp, IOutward } from './Icons';

let known = '';

export default function HelpMenu({ labeled }: { labeled?: boolean }) {
  const t = useT();
  const h = t.help;
  const [version, setVersion] = useState(known);
  useEffect(() => {
    if (known) return;
    getVersion().then((v) => { known = v; setVersion(v); }).catch(() => {});
  }, []);

  const go = (url: string, close: () => void) => { close(); void openUrl(url).catch(() => window.open(url, '_blank')); };
  const items = [
    { key: 'guide', icon: <IBook size={15} />, label: h.guide, url: GUIDE_URL },
    { key: 'github', icon: <IGithub size={15} />, label: h.github, url: REPO_URL },
    { key: 'feedback', icon: <IChat size={15} />, label: h.feedback, url: feedbackUrl(version, navigator.platform) },
  ];

  return (
    <RailPopover
      align="bottom"
      trigger={(open, toggle) => (
        <RailButton tip={h.title} label={labeled ? h.title : undefined} expanded={open} onClick={toggle}>
          <IHelp />
        </RailButton>
      )}
    >
      {(close) => (
        <>
          {items.map((i) => (
            <button key={i.key} type="button" role="menuitem" className="help-item" onClick={() => go(i.url, close)}>
              <span className="help-ic">{i.icon}</span>
              <span className="help-label">{i.label}</span>
              <IOutward size={13} className="help-out" />
            </button>
          ))}
        </>
      )}
    </RailPopover>
  );
}
