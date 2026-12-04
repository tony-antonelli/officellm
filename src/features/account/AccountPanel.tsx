import { useRef, useState } from 'react';
import { cancelSignIn, signIn, signOut, useAccount } from '../../shared/account';
import { useT } from '../../shared/i18n';
import type { Account, AuthProvider } from '../../shared/types';
import { IGithub, IGoogle } from '../../shared/ui/BrandIcons';

const PROVIDER_NAME: Record<string, string> = { google: 'Google', github: 'GitHub' };

const errText = (e: unknown) => String((e as { message?: string })?.message ?? e);

export function Avatar({ account, size = 36 }: { account: Account; size?: number }) {
  const [broken, setBroken] = useState(false);
  const initial = (account.name || account.email || '?').trim().charAt(0).toUpperCase();
  return account.avatarUrl && !broken
    ? <img className="avatar" src={account.avatarUrl} alt="" width={size} height={size} referrerPolicy="no-referrer" onError={() => setBroken(true)} />
    : <span className="avatar initial" style={{ width: size, height: size, fontSize: size * 0.42 }}>{initial}</span>;
}

export function SignInButtons({ onSignedIn }: { onSignedIn?: (a: Account) => void }) {
  const t = useT();
  const { signingIn } = useAccount();
  const [error, setError] = useState('');
  const cancelled = useRef(false);

  const go = async (p: AuthProvider) => {
    setError('');
    cancelled.current = false;
    try {
      const a = await signIn(p);
      onSignedIn?.(a);
    } catch (e) {
      if (!cancelled.current) setError(errText(e));
    }
  };

  const cancel = () => {
    cancelled.current = true;
    cancelSignIn();
  };

  if (signingIn) {
    return (
      <div className="signin-wait" role="status">
        <span className="spinner" />
        <div className="signin-wait-text">
          <div>{t.account.waiting}</div>
          <div className="muted">{t.account.waitingHint}</div>
        </div>
        <button className="btn sm" onClick={cancel}>{t.common.cancel}</button>
      </div>
    );
  }

  return (
    <div className="signin">
      <button className="btn signin-btn" onClick={() => go('google')}><IGoogle /> {t.account.google}</button>
      <button className="btn signin-btn" onClick={() => go('github')}><IGithub /> {t.account.github}</button>
      {error && <div className="signin-error" role="alert">{error}</div>}
    </div>
  );
}

export function AccountCard({ account }: { account: Account }) {
  const t = useT();
  const [busy, setBusy] = useState(false);
  const out = async () => {
    setBusy(true);
    try {
      await signOut();
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="account-card">
      <Avatar account={account} />
      <div className="account-main">
        <div className="account-name ellipsis">{account.name || account.email}</div>
        <div className="account-meta">
          {account.email && <>{account.email} · </>}
          {t.account.signedInWith(PROVIDER_NAME[account.provider] || account.provider)}
        </div>
      </div>
      <button className="btn sm" disabled={busy} onClick={out}>{busy ? t.account.signingOut : t.account.signOut}</button>
    </div>
  );
}
