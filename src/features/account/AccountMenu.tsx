import { useEffect, useRef, useState } from 'react';
import { signOut, useAccount } from '../../shared/account';
import { useT } from '../../shared/i18n';
import { useOpenSettings } from '../../shared/ui/SettingsContext';
import { IGear, ISignOut, IUser } from '../../shared/ui/Icons';
import { Avatar } from './AccountPanel';

const PROVIDER_NAME: Record<string, string> = { google: 'Google', github: 'GitHub' };

export default function AccountMenu() {
  const t = useT();
  const openSettings = useOpenSettings();
  const { account } = useAccount();
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const box = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const down = (e: MouseEvent) => { if (!box.current?.contains(e.target as Node)) setOpen(false); };
    const key = (e: KeyboardEvent) => { if (e.key === 'Escape') setOpen(false); };
    window.addEventListener('mousedown', down);
    window.addEventListener('keydown', key);
    return () => { window.removeEventListener('mousedown', down); window.removeEventListener('keydown', key); };
  }, [open]);

  const settings = () => { setOpen(false); openSettings('account'); };

  const out = async () => {
    setBusy(true);
    try {
      await signOut();
      setOpen(false);
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="acct" ref={box}>
      <button
        className={`acct-btn ${open ? 'on' : ''}`}
        title={account ? account.name || account.email || t.account.title : t.account.title}
        aria-haspopup="menu" aria-expanded={open}
        onClick={() => setOpen((v) => !v)}
      >
        {account ? <Avatar account={account} size={24} /> : <span className="acct-anon"><IUser size={15} /></span>}
      </button>
      {open && (
        <div className="acct-pop" role="menu">
          {account ? (
            <>
              <div className="acct-who">
                <Avatar account={account} size={36} />
                <div className="acct-who-text">
                  <div className="acct-name">{account.name || account.email}</div>
                  <div className="acct-sub">{account.name && account.email ? account.email : t.account.signedInWith(PROVIDER_NAME[account.provider] ?? account.provider)}</div>
                </div>
              </div>
              <div className="acct-sep" />
              <button role="menuitem" onClick={settings}><IGear size={14} /> {t.account.settings}</button>
              <button role="menuitem" className="danger" disabled={busy} onClick={out}>
                <ISignOut size={14} /> {busy ? t.account.signingOut : t.account.signOut}
              </button>
            </>
          ) : (
            <>
              <div className="acct-note">{t.account.notSignedIn}</div>
              <button role="menuitem" onClick={settings}><IUser size={14} /> {t.account.signIn}</button>
            </>
          )}
        </div>
      )}
    </div>
  );
}
