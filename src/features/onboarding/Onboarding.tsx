import { useState, type ReactNode } from 'react';
import appMark from '../../assets/app-mark.svg';
import { finishOnboarding, useAccount } from '../../shared/account';
import { useT, type Dict } from '../../shared/i18n';
import { usableLlms } from '../../shared/llm';
import { updateSettings, useSettings, type Lang } from '../../shared/settings';
import type { Llm } from '../../shared/types';
import {
  IArrowLeft, IArrowRight, ICheck, IDoc, IFolder, IGlobe, IInfo, ISkill, ISpark, ITerminal, ITruth,
} from '../../shared/ui/Icons';
import { AccountCard, SignInButtons } from '../account/AccountPanel';

export type OnboardingIntent = 'new' | 'open' | null;

const LANGS: { id: Lang; name: string; sub: string }[] = [
  { id: 'vi', name: 'Tiếng Việt', sub: 'Vietnamese' },
  { id: 'en', name: 'English', sub: 'Tiếng Anh' },
];

const STEPS = ['llm', 'account', 'ready'] as const;
type SetupStep = (typeof STEPS)[number];
type Step = 'welcome' | SetupStep;

const stepLabel = (o: Dict['onboarding'], s: SetupStep) =>
  s === 'llm' ? o.stepLlm : s === 'account' ? o.stepAccount : o.stepReady;

function llmLine(l: Llm, t: Dict) {
  if (!l.supported) return t.llm.soon;
  if (!l.available) return t.llm.notInstalled;
  const v = l.version.match(/\d+\.\d+(\.\d+)?/)?.[0];
  return v ? `v${v}` : t.llm.installed;
}

const Wordmark = () => (
  <span className="ob-wordmark"><img src={appMark} alt="" width={20} height={20} />OfficeLLM</span>
);

const RadioMark = ({ on }: { on: boolean }) => <span className={`st-radio ${on ? 'on' : ''}`} aria-hidden="true" />;

function Glimpse({ icon, tone, title, sub, tilt, live, done }: {
  icon: ReactNode; tone: string; title: string; sub: string; tilt: string; live?: boolean; done?: boolean;
}) {
  return (
    <div className={`ob-glimpse tilt-${tilt}`}>
      <span className={`ob-glimpse-ic ${tone}`}>{icon}</span>
      <span className="ob-glimpse-main">
        <span className="ob-glimpse-title">{title}</span>
        <span className="ob-glimpse-sub">{sub}</span>
      </span>
      {live && <span className="ob-live"><span /><span /><span /></span>}
      {done && <span className="ob-glimpse-done"><ICheck size={11} /></span>}
    </div>
  );
}

function Welcome({ onStart }: { onStart: () => void }) {
  const o = useT().onboarding;
  const { lang } = useSettings();
  return (
    <div className="ob ob-welcome">
      <div className="ob-drag" data-tauri-drag-region />
      <section className="ob-welcome-main">
        <div className="ob-welcome-col">
          <Wordmark />
          <h1 className="ob-display">{o.headline}<br /><em>{o.headlineEm}</em></h1>
          <p className="ob-lead">{o.lead}</p>
          <div className="ob-field">
            <div className="ob-field-label"><IGlobe size={13} /> {o.pickLanguage}</div>
            <div className="ob-options two" role="radiogroup" aria-label={o.pickLanguage}>
              {LANGS.map((l) => (
                <button key={l.id} role="radio" aria-checked={lang === l.id} className={`ob-option ${lang === l.id ? 'on' : ''}`} onClick={() => updateSettings({ lang: l.id })}>
                  <span className="ob-option-main">
                    <span className="ob-option-title">{l.name}</span>
                    <span className="ob-option-sub">{l.sub}</span>
                  </span>
                  <RadioMark on={lang === l.id} />
                </button>
              ))}
            </div>
          </div>
          <div className="ob-welcome-actions">
            <button className="btn primary lg" onClick={onStart}>{o.start} <IArrowRight size={14} /></button>
            <span className="ob-hint">{o.quick}</span>
          </div>
        </div>
      </section>
      <aside className="ob-welcome-side" aria-hidden="true">
        <div className="ob-dots" />
        <div className="ob-stack">
          <Glimpse icon={<ITruth size={15} />} tone="green" title={o.cardTruthTitle} sub={o.cardTruthSub} tilt="a" />
          <Glimpse icon={<ISpark size={15} />} tone="ink" title={o.cardAgentTitle} sub={o.cardAgentSub} tilt="b" live />
          <Glimpse icon={<ISkill size={15} />} tone="sun" title={o.cardSkillTitle} sub={o.cardSkillSub} tilt="c" />
          <Glimpse icon={<IDoc size={15} />} tone="blue" title={o.cardPdfTitle} sub={o.cardPdfSub} tilt="d" done />
        </div>
      </aside>
    </div>
  );
}

function Rail({ index, onBack, onJump, busy }: { index: number; onBack: () => void; onJump: (s: SetupStep) => void; busy: boolean }) {
  const o = useT().onboarding;
  return (
    <aside className="ob-rail">
      <div className="ob-rail-panel">
        <div className="ob-dots dark" />
        <header className="ob-rail-head">
          <Wordmark />
          <button className="ob-icon-btn" onClick={onBack} disabled={busy} aria-label={o.back} title={o.back}><IArrowLeft size={15} /></button>
        </header>
        <ol className="ob-stepper" aria-label={o.steps}>
          {STEPS.map((s, i) => {
            const done = i < index;
            const current = i === index;
            return (
              <li key={s} className={`${done ? 'done' : ''} ${current ? 'current' : ''}`} aria-current={current ? 'step' : undefined}>
                <button disabled={!done || busy} onClick={() => onJump(s)}>
                  <span className="ob-step-dot">{done ? <ICheck size={10} /> : current ? <span /> : null}</span>
                  <span className="ob-step-label">{stepLabel(o, s)}</span>
                </button>
              </li>
            );
          })}
        </ol>
        <footer className="ob-rail-foot">{o.tips}</footer>
      </div>
    </aside>
  );
}

function Heading({ title, description }: { title: ReactNode; description?: ReactNode }) {
  return (
    <div className="ob-heading" aria-live="polite">
      <h1>{title}</h1>
      {description && <p>{description}</p>}
    </div>
  );
}

export default function Onboarding({ llms, detecting, onFinish }: {
  llms: Llm[]; detecting: boolean; onFinish: (intent: OnboardingIntent) => void;
}) {
  const t = useT();
  const o = t.onboarding;
  const { account, signingIn } = useAccount();
  const [step, setStep] = useState<Step>('welcome');
  const [finishing, setFinishing] = useState(false);
  const ready = usableLlms(llms);
  const busy = !!signingIn || finishing;

  const finish = async (intent: OnboardingIntent) => {
    setFinishing(true);
    try {
      await finishOnboarding();
      onFinish(intent);
    } finally {
      setFinishing(false);
    }
  };

  if (step === 'welcome') return <Welcome onStart={() => setStep('llm')} />;

  const index = STEPS.indexOf(step);
  const next = () => setStep(STEPS[index + 1]);
  const back = () => setStep(index <= 0 ? 'welcome' : STEPS[index - 1]);
  const firstName = account?.name?.trim().split(/\s+/).pop() || '';

  return (
    <div className="ob">
      <div className="ob-drag" data-tauri-drag-region />
      <div className="ob-shell">
        <Rail index={index} onBack={back} onJump={setStep} busy={busy} />
        <main className="ob-main">
          <div className="ob-column">
            <div className="ob-progress" aria-hidden="true">
              <button className="ob-icon-btn light" onClick={back} disabled={busy}><IArrowLeft size={15} /></button>
              {STEPS.map((s, i) => <span key={s} className={i <= index ? 'on' : ''} />)}
              <em>{stepLabel(o, step)}</em>
            </div>

            <div className="ob-step" key={step}>
              {step === 'llm' && (
                <>
                  <Heading title={o.llmTitle} description={o.llmSub} />
                  <div className="ob-options">
                    {detecting && llms.length === 0 && (
                      <div className="ob-option static">
                        <span className="ob-option-ic"><span className="spinner sm" /></span>
                        <span className="ob-option-main"><span className="ob-option-title">{t.llm.detecting}</span></span>
                      </div>
                    )}
                    {llms.map((l) => {
                      const ok = l.available && l.supported;
                      return (
                        <div key={l.id} className={`ob-option static ${ok ? '' : 'off'}`} title={l.available ? l.path : l.hint}>
                          <span className="ob-option-ic"><ITerminal size={16} /></span>
                          <span className="ob-option-main">
                            <span className="ob-option-title">{l.name}</span>
                            <span className="ob-option-sub">{l.available ? l.path : l.hint || llmLine(l, t)}</span>
                          </span>
                          <span className={`st-pill ${ok ? 'ok' : ''}`}>{ok ? <ICheck size={11} /> : <IInfo size={11} />} {llmLine(l, t)}</span>
                        </div>
                      );
                    })}
                  </div>
                  {!detecting && (
                    <p className={`ob-note ${ready.length ? 'ok' : ''}`}>
                      {ready.length ? <ICheck size={12} /> : <IInfo size={12} />} {ready.length ? o.llmReady(ready.length) : o.llmNone}
                    </p>
                  )}
                  <div className="ob-foot">
                    <button className="btn primary lg" onClick={next}>{o.next} <IArrowRight size={14} /></button>
                  </div>
                </>
              )}

              {step === 'account' && (
                <>
                  <Heading
                    title={account ? o.signedIn(firstName || account.email || '') : o.accountTitle}
                    description={account ? t.account.why : o.accountSub}
                  />
                  <div className="ob-account">{account ? <AccountCard account={account} /> : <SignInButtons />}</div>
                  <div className="ob-foot">
                    {account
                      ? <button className="btn primary lg" onClick={next}>{o.next} <IArrowRight size={14} /></button>
                      : <button className="btn lg" disabled={busy} onClick={next}>{o.skip}</button>}
                  </div>
                </>
              )}

              {step === 'ready' && (
                <>
                  <Heading title={o.readyTitle(firstName)} description={o.readySub} />
                  <div className="ob-options">
                    <button className="ob-option" disabled={finishing} onClick={() => finish('new')}>
                      <span className="ob-option-ic blue"><IDoc size={16} /></span>
                      <span className="ob-option-main">
                        <span className="ob-option-title">{o.newDocs}</span>
                        <span className="ob-option-sub">{o.newDocsSub}</span>
                      </span>
                      <IArrowRight size={14} />
                    </button>
                    <button className="ob-option" disabled={finishing} onClick={() => finish('open')}>
                      <span className="ob-option-ic green"><IFolder size={16} /></span>
                      <span className="ob-option-main">
                        <span className="ob-option-title">{o.openFolder}</span>
                        <span className="ob-option-sub">{o.openFolderSub}</span>
                      </span>
                      <IArrowRight size={14} />
                    </button>
                  </div>
                  <div className="ob-foot">
                    <button className="btn lg" disabled={finishing} onClick={() => finish(null)}>{o.later}</button>
                  </div>
                </>
              )}
            </div>
          </div>
        </main>
      </div>
    </div>
  );
}
