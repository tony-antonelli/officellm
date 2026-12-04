import { getVersion } from '@tauri-apps/api/app';
import { useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { signOut, useAccount } from '../../shared/account';
import { LlmIcon } from '../../shared/ui/LlmIcon';
import { useT, type Dict } from '../../shared/i18n';
import { updateSettings, useSettings, type Lang } from '../../shared/settings';
import type { Llm } from '../../shared/types';
import {
  ICheck, IClose, ICpu, IDatabase, IFolder, IGlobe, IInfo, IKey, ILaptop, IMail, ISearch, IServer, ISignOut, ISkill,
  ISpark, ITerminal, IUser,
} from '../../shared/ui/Icons';
import type { SettingsPage } from '../../shared/ui/SettingsContext';
import { Avatar, SignInButtons } from '../account/AccountPanel';
import AgentsSettings from '../agents/AgentsSettings';
import SkillsManager from '../skills/SkillsManager';

const LANGS: { id: Lang; name: string; native: string }[] = [
  { id: 'vi', name: 'Tiếng Việt', native: 'Vietnamese' },
  { id: 'en', name: 'English', native: 'Tiếng Anh' },
];

const PROVIDER_NAME: Record<string, string> = { google: 'Google', github: 'GitHub' };

type Scope = 'account' | 'device' | 'all';
type NavItem = { id: SettingsPage; label: string; icon: ReactNode; keywords: string; scope: Scope };
type NavGroup = { label: string; items: NavItem[] };

const nav = (t: Dict): NavGroup[] => [
  {
    label: t.settings.pageAccount,
    items: [{ id: 'account', label: t.settings.profile, icon: <IUser size={16} />, keywords: 'account email google github login tài khoản đăng nhập', scope: 'account' }],
  },
  {
    label: t.settings.groupAi,
    items: [
      { id: 'agents', label: t.settings.pageAgents, icon: <ISpark size={16} />, keywords: 'agent instructions hướng dẫn vai trò', scope: 'all' },
      { id: 'skills', label: t.settings.pageSkills, icon: <ISkill size={16} />, keywords: 'skill market kỹ năng global dùng chung', scope: 'all' },
      { id: 'llms', label: t.settings.pageLlms, icon: <ICpu size={16} />, keywords: 'llm claude codex gemini cli', scope: 'device' },
    ],
  },
  {
    label: t.settings.groupApp,
    items: [
      { id: 'language', label: t.settings.pageLanguage, icon: <IGlobe size={16} />, keywords: 'language ngôn ngữ tiếng việt english', scope: 'device' },
      { id: 'data', label: t.settings.pageData, icon: <IDatabase size={16} />, keywords: 'data storage dữ liệu lưu trữ', scope: 'device' },
      { id: 'about', label: t.settings.pageAbout, icon: <IInfo size={16} />, keywords: 'about version phiên bản giới thiệu', scope: 'device' },
    ],
  },
];

function ScopeBadge({ scope }: { scope: Scope }) {
  const s = useT().settings;
  const icon = scope === 'account' ? <IUser size={12} /> : scope === 'all' ? <IGlobe size={12} /> : <ILaptop size={12} />;
  const label = scope === 'account' ? s.scopeAccount : scope === 'all' ? s.scopeAll : s.scopeDevice;
  return <span className="st-scope">{icon}{label}</span>;
}

function Section({ title, description, action, children }: { title?: ReactNode; description?: ReactNode; action?: ReactNode; children: ReactNode }) {
  return (
    <section className="st-section">
      {(title || description || action) && (
        <div className="st-section-head">
          <div>
            {title && <h3>{title}</h3>}
            {description && <p>{description}</p>}
          </div>
          {action}
        </div>
      )}
      {children}
    </section>
  );
}

function Card({ children }: { children: ReactNode }) {
  return <div className="st-card">{children}</div>;
}

function Row({ icon, label, hint, children, onClick, on }: {
  icon?: ReactNode; label: ReactNode; hint?: ReactNode; children?: ReactNode; onClick?: () => void; on?: boolean;
}) {
  const body = (
    <>
      {icon && <span className="st-row-ic">{icon}</span>}
      <span className="st-row-main">
        <span className="st-row-label">{label}</span>
        {hint && <span className="st-row-hint">{hint}</span>}
      </span>
      {children !== undefined && <span className="st-row-side">{children}</span>}
    </>
  );
  return onClick
    ? <button type="button" role="radio" aria-checked={!!on} className={`st-row clickable ${on ? 'on' : ''}`} onClick={onClick}>{body}</button>
    : <div className="st-row">{body}</div>;
}

const RadioMark = ({ on }: { on: boolean }) => <span className={`st-radio ${on ? 'on' : ''}`} aria-hidden="true" />;

function AccountPage() {
  const t = useT();
  const s = t.settings;
  const { account, server } = useAccount();
  const [busy, setBusy] = useState(false);

  const out = async () => {
    setBusy(true);
    try { await signOut(); } finally { setBusy(false); }
  };

  if (!account) {
    return (
      <Section title={s.signInTitle} description={t.account.signedOut}>
        <Card>
          <div className="st-signin"><SignInButtons /></div>
        </Card>
        <p className="st-note"><IInfo size={12} /> {t.account.why}</p>
      </Section>
    );
  }

  const provider = PROVIDER_NAME[account.provider] ?? account.provider;
  return (
    <>
      <Section>
        <div className="st-profile">
          <Avatar account={account} size={52} />
          <div className="st-profile-text">
            <div className="st-profile-name">{account.name || account.email}</div>
            <div className="st-profile-sub"><IKey size={12} /> {t.account.signedInWith(provider)}</div>
          </div>
        </div>
      </Section>
      <Section title={s.accountInfo}>
        <Card>
          <Row icon={<IUser size={16} />} label={s.name}><span className="st-value">{account.name || '—'}</span></Row>
          <Row icon={<IMail size={16} />} label={s.email}><span className="st-value">{account.email || '—'}</span></Row>
          <Row icon={<IKey size={16} />} label={s.provider}><span className="st-value">{provider}</span></Row>
          {server && <Row icon={<IServer size={16} />} label={s.server}><span className="st-value mono" title={server}>{server}</span></Row>}
        </Card>
      </Section>
      <Section title={s.session}>
        <Card>
          <Row icon={<ISignOut size={16} />} label={s.signOutRow} hint={s.signOutHint}>
            <button className="btn sm danger-soft" disabled={busy} onClick={out}>
              {busy ? <span className="spinner sm" /> : <ISignOut size={13} />} {busy ? t.account.signingOut : t.account.signOut}
            </button>
          </Row>
        </Card>
      </Section>
    </>
  );
}

function LlmsPage({ llms, detecting }: { llms: Llm[]; detecting: boolean }) {
  const t = useT();
  const s = t.settings;
  return (
    <Section title={s.detected}>
      <Card>
        {detecting && !llms.length && <Row icon={<span className="spinner sm" />} label={s.llmsDetecting} />}
        {!detecting && !llms.length && <Row icon={<ITerminal size={16} />} label={s.llmsNone} />}
        {llms.map((l) => {
          const ok = l.available && l.supported;
          const version = l.version.match(/\d+\.\d+(\.\d+)?/)?.[0];
          const status = !l.supported ? s.soon : !l.available ? s.notInstalled : version ? `v${version}` : s.installed;
          return (
            <Row key={l.id} icon={<LlmIcon id={l.id} size={16} />} label={l.name} hint={l.available ? <code>{l.path}</code> : l.hint}>
              <span className={`st-pill ${ok ? 'ok' : ''}`}>{ok ? <ICheck size={11} /> : <IInfo size={11} />} {status}</span>
            </Row>
          );
        })}
      </Card>
    </Section>
  );
}

function LanguagePage() {
  const t = useT();
  const { lang } = useSettings();
  return (
    <Section title={t.settings.appearanceLang} description={t.settings.languageHint}>
      <Card>
        <div role="radiogroup" aria-label={t.settings.language}>
          {LANGS.map((l) => (
            <Row key={l.id} icon={<IGlobe size={16} />} label={l.name} hint={l.native} on={lang === l.id} onClick={() => updateSettings({ lang: l.id })}>
              <RadioMark on={lang === l.id} />
            </Row>
          ))}
        </div>
      </Card>
    </Section>
  );
}

function DataPage() {
  const s = useT().settings;
  return (
    <Section>
      <Card>
        <Row icon={<IFolder size={16} />} label={s.dataWhere} hint={s.storageText}><span className="st-scope"><IFolder size={12} />{s.projectData}</span></Row>
        <Row icon={<IDatabase size={16} />} label={s.dataApp} hint={s.dataAppText}><span className="st-scope"><ILaptop size={12} />{s.appData}</span></Row>
      </Card>
    </Section>
  );
}

function AboutPage() {
  const t = useT();
  const [version, setVersion] = useState('');
  useEffect(() => { getVersion().then(setVersion).catch(() => setVersion('')); }, []);
  return (
    <Section>
      <Card>
        <Row icon={<ISpark size={16} />} label="OfficeLLM" hint={t.settings.aboutText} />
        <Row icon={<IInfo size={16} />} label={t.settings.version}><span className="st-value mono">{version ? `v${version}` : '—'}</span></Row>
      </Card>
    </Section>
  );
}

const DESCRIPTIONS = (t: Dict): Partial<Record<SettingsPage, string>> => ({
  account: t.settings.descAccount,
  llms: t.settings.descLlms,
  data: t.settings.descData,
  about: t.settings.descAbout,
});

export default function SettingsDialog({ llms, detecting, page, onPage, onClose }: {
  llms: Llm[]; detecting: boolean; page: SettingsPage; onPage: (p: SettingsPage) => void; onClose: () => void;
}) {
  const t = useT();
  const { account } = useAccount();
  const [query, setQuery] = useState('');
  const body = useRef<HTMLDivElement>(null);
  const groups = nav(t);
  const all = groups.flatMap((g) => g.items);
  const current = all.find((i) => i.id === page) ?? all[0];
  const description = DESCRIPTIONS(t)[current.id];

  const shown = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return groups;
    return groups
      .map((g) => ({ ...g, items: g.items.filter((i) => `${i.label} ${i.keywords}`.toLowerCase().includes(q)) }))
      .filter((g) => g.items.length);
  }, [query, t]);

  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (e.key !== 'Escape') return;
      if (query) { setQuery(''); return; }
      onClose();
    };
    window.addEventListener('keydown', key);
    return () => window.removeEventListener('keydown', key);
  }, [onClose, query]);

  useEffect(() => { body.current?.scrollTo({ top: 0 }); }, [current.id]);

  return (
    <div className="st" role="dialog" aria-modal="true" aria-label={t.settings.title}>
      <div className="st-drag" data-tauri-drag-region />
      <div className="st-shell">
        <aside className="st-side">
          <div className="st-side-head">
            <h1>{t.settings.title}</h1>
          </div>
          <label className="st-search">
            <ISearch size={15} />
            <input value={query} placeholder={t.settings.search} onChange={(e) => setQuery(e.target.value)} />
            {query && <button type="button" className="st-search-clear" aria-label={t.common.close} onClick={() => setQuery('')}><IClose size={11} /></button>}
          </label>
          <nav className="st-nav" aria-label={t.settings.title}>
            {shown.map((g) => (
              <section key={g.label} className="st-group">
                <h2>{g.label}</h2>
                <ul>
                  {g.items.map((i) => (
                    <li key={i.id}>
                      <button
                        className={`st-item ${i.id === current.id ? 'on' : ''}`}
                        aria-current={i.id === current.id ? 'page' : undefined}
                        onClick={() => { onPage(i.id); setQuery(''); }}
                      >
                        {i.icon}<span>{i.label}</span>
                      </button>
                    </li>
                  ))}
                </ul>
              </section>
            ))}
            {!shown.length && <p className="st-empty">{t.settings.noResults}</p>}
          </nav>
          <button className="st-me" onClick={() => onPage('account')}>
            {account ? <Avatar account={account} size={28} /> : <span className="st-me-anon"><IUser size={14} /></span>}
            <span className="st-me-text">
              <span className="st-me-name">{account ? account.name || account.email : t.settings.guest}</span>
              <span className="st-me-sub">{account ? account.email : t.settings.guestSub}</span>
            </span>
          </button>
        </aside>

        <main className="st-main">
          <header className="st-head">
            <div className="st-head-title">
              {current.icon}
              <h2>{current.label}</h2>
              <ScopeBadge scope={current.scope} />
            </div>
            <button className="st-close" onClick={onClose} aria-label={t.settings.close}>
              <IClose size={12} /><kbd>Esc</kbd>
            </button>
          </header>
          <div className="st-body" ref={body}>
            <div className="st-column" key={current.id}>
              {description && <p className="st-desc">{description}</p>}
              {current.id === 'account' && <AccountPage />}
              {current.id === 'agents' && <AgentsSettings llms={llms} />}
              {current.id === 'skills' && <SkillsManager />}
              {current.id === 'llms' && <LlmsPage llms={llms} detecting={detecting} />}
              {current.id === 'language' && <LanguagePage />}
              {current.id === 'data' && <DataPage />}
              {current.id === 'about' && <AboutPage />}
            </div>
          </div>
        </main>
      </div>
    </div>
  );
}
