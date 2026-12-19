import { useEffect, useRef, useState } from 'react';
import { controlApi } from '../../shared/api/client';
import { onAppSignal } from '../../shared/appActions';
import { useAccount } from '../../shared/account';
import { useT } from '../../shared/i18n';
import type { ControlState } from '../../shared/types';
import { ICheck, IGlobe, IInfo, ILaptop, IPhone, IRefresh } from '../../shared/ui/Icons';
import { SignInButtons } from '../account/AccountPanel';
import { QrCode } from '../slides/RemoteCard';
import { Card, Row, Section } from './parts';

const COPIED_MS = 2000;

export default function RemotePage() {
  const s = useT().settings;
  const { account } = useAccount();
  const [state, setState] = useState<ControlState | null>(null);
  const [name, setName] = useState('');
  const [shown, setShown] = useState(false);
  const [ask, setAsk] = useState(false);
  const [copied, setCopied] = useState(false);
  const [error, setError] = useState('');
  const typing = useRef(false);

  const take = (next: ControlState) => {
    setState(next);
    if (!typing.current) setName(next.name);
  };
  const run = (job: Promise<ControlState>) => {
    setError('');
    return job.then(take).catch((e) => setError(String((e as { message?: string })?.message ?? e)));
  };

  useEffect(() => {
    void run(controlApi.state());
    return onAppSignal((a) => { if (a.type === 'control') take(a.state); });
  }, []);
  useEffect(() => {
    if (!copied) return;
    const id = window.setTimeout(() => setCopied(false), COPIED_MS);
    return () => window.clearTimeout(id);
  }, [copied]);

  const on = !!state?.enabled;
  const online = state?.status === 'online';
  const rename = () => {
    typing.current = false;
    if (state && name.trim() !== state.name) void run(controlApi.set({ name: name.trim() }));
  };
  const toggle = () => {
    setShown(false);
    setAsk(false);
    void run(controlApi.set({ on: !on }));
  };
  const renew = () => {
    if (!ask) { setAsk(true); return; }
    setAsk(false);
    void run(controlApi.renew());
  };

  return (
    <>
      <Section>
        <Card>
          <Row icon={<IPhone size={16} />} label={s.remoteAllow} hint={error || s.remoteAllowHint}>
            <button type="button" role="switch" aria-checked={on} aria-label={s.remoteAllow} className={`st-switch ${on ? 'on' : ''}`} disabled={!state} onClick={toggle} />
          </Row>
          {on && (
            <Row icon={<IGlobe size={16} />} label={s.remoteStatus} hint={online ? s.remotePhones(state!.phones) : s.remoteStatusHint[state!.status]}>
              <span className={`st-pill ${online ? 'ok' : ''}`} role="status">
                {online ? <ICheck size={11} /> : state!.status === 'connecting' ? <span className="spinner sm" /> : <IInfo size={11} />} {s.remoteStates[state!.status]}
              </span>
            </Row>
          )}
          {on && (
            <Row icon={<ILaptop size={16} />} label={s.remoteName} hint={s.remoteNameHint}>
              <input
                className="st-input" aria-label={s.remoteName} maxLength={60} value={name}
                onFocus={() => { typing.current = true; }}
                onChange={(e) => setName(e.target.value)}
                onBlur={rename}
                onKeyDown={(e) => { if (e.key === 'Enter') e.currentTarget.blur(); }}
              />
            </Row>
          )}
        </Card>
      </Section>
      {on && !account && (
        <Section title={s.signInTitle} description={s.remoteSignIn}>
          <Card><div className="st-signin"><SignInButtons /></div></Card>
        </Section>
      )}
      {on && account && state?.link && (
        <Section title={s.remoteLink} description={s.remoteLinkHint(account.email || account.name)}>
          <Card>
            {shown ? (
              <div className="st-qr">
                <QrCode text={state.link} label={s.remoteScan} />
                <p>{s.remoteScan}</p>
              </div>
            ) : null}
            <Row icon={<IPhone size={16} />} label={s.remoteQr} hint={s.remoteQrHint}>
              <button className="btn sm" aria-expanded={shown} onClick={() => setShown((v) => !v)}>{shown ? s.remoteQrHide : s.remoteQrShow}</button>
              <button className="btn sm" onClick={() => { navigator.clipboard.writeText(state.link!).then(() => setCopied(true)).catch((e) => setError(String(e))); }}>{copied ? s.remoteCopied : s.remoteCopy}</button>
            </Row>
            <Row icon={<IRefresh size={16} />} label={s.remoteRenew} hint={s.remoteRenewHint}>
              <button className="btn sm danger-soft" onClick={renew} onBlur={() => setAsk(false)}>{ask ? s.remoteRenewAsk : s.remoteRenew}</button>
            </Row>
          </Card>
        </Section>
      )}
      <p className="st-note"><IInfo size={12} /> {s.remoteNote}</p>
    </>
  );
}
