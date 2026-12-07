import '@fontsource-variable/newsreader/opsz.css';
import '@fontsource-variable/newsreader/opsz-italic.css';
import { useEffect, useRef, useState, type ReactNode } from 'react';
import ConnectRuntime, { CONNECTABLE, useSignedIn } from '../runtimes/ConnectRuntime';
import ApiSetup, { API_RUNTIMES, FREE_RUNTIME, FreeCard, PoweredBy } from '../runtimes/ApiSetup';
import { openUrl } from '@tauri-apps/plugin-opener';
import appMark from '../../assets/app-mark.png';
import reportVi from '../../assets/onboarding/report-vi.jpg';
import reportEn from '../../assets/onboarding/report-en.jpg';
import coverVi from '../../assets/onboarding/slide-cover-vi.jpg';
import coverEn from '../../assets/onboarding/slide-cover-en.jpg';
import chartVi from '../../assets/onboarding/slide-chart-vi.jpg';
import chartEn from '../../assets/onboarding/slide-chart-en.jpg';
import { finishOnboarding, useAccount } from '../../shared/account';
import { LlmIcon } from '../../shared/ui/LlmIcon';
import { useT, type Dict } from '../../shared/i18n';
import { usableLlms } from '../../shared/llm';
import { updateSettings, useSettings, type Lang } from '../../shared/settings';
import type { Llm } from '../../shared/types';
import { setupApi } from '../../shared/api/client';
import type { SetupItem } from '../../shared/types';
import {
  IArrowLeft, IArrowRight, ICheck, ICopy, IDoc, IDots, IDownload, IFiles, IGlobe, IInfo, IPen, IRefresh, ISlides,
  ISpark, ITerminal, ITruth,
} from '../../shared/ui/Icons';
import { AccountCard, SignInButtons } from '../account/AccountPanel';

export type OnboardingIntent = 'new' | null;

const LANGS: { id: Lang; name: string; sub: string }[] = [
  { id: 'vi', name: 'Tiếng Việt', sub: 'Vietnamese' },
  { id: 'en', name: 'English', sub: 'Tiếng Anh' },
];

const STEPS = ['llm', 'use', 'account', 'prepare'] as const;
type SetupStep = (typeof STEPS)[number];
type Step = 'welcome' | SetupStep;

const stepLabel = (o: Dict['onboarding'], s: SetupStep) =>
  s === 'llm' ? o.stepLlm : s === 'use' ? o.stepUse : s === 'account' ? o.stepAccount : o.stepPrepare;

const IS_WINDOWS = /windows/i.test(navigator.userAgent);

const INSTALL: Record<string, { cmd: string; url: string }> = {
  claude: { cmd: 'npm install -g @anthropic-ai/claude-code', url: 'https://docs.anthropic.com/en/docs/claude-code/setup' },
  codex: { cmd: 'npm install -g @openai/codex', url: 'https://github.com/openai/codex' },
  gemini: { cmd: 'npm install -g @google/gemini-cli', url: 'https://github.com/google-gemini/gemini-cli' },
  copilot: { cmd: IS_WINDOWS ? 'winget install GitHub.Copilot' : 'npm install -g @github/copilot', url: 'https://docs.github.com/en/copilot/how-tos/copilot-cli/set-up-copilot-cli/install-copilot-cli' },
};

const USES = ['thesis', 'report', 'paper', 'slides', 'study', 'other'] as const;
const USE_ICON: Record<(typeof USES)[number], ReactNode> = {
  thesis: <IDoc size={16} />, report: <IFiles size={16} />, paper: <ITruth size={16} />,
  slides: <ISlides size={16} />, study: <IPen size={16} />, other: <IDots size={16} />,
};

function llmLine(l: Llm, t: Dict) {
  if (!l.supported) return t.llm.soon;
  if (!l.available) return t.llm.notInstalled;
  const v = l.version.match(/\d+\.\d+(\.\d+)?/)?.[0];
  return v ? `v${v}` : t.llm.installed;
}

const SHOWCASE: Record<Lang, { report: string; cover: string; chart: string }> = {
  vi: { report: reportVi, cover: coverVi, chart: chartVi },
  en: { report: reportEn, cover: coverEn, chart: chartEn },
};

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
        <div className="ob-show">
          <img className="ob-sheet ob-sheet-cover" src={SHOWCASE[lang].cover} alt="" draggable={false} />
          <img className="ob-sheet ob-sheet-page" src={SHOWCASE[lang].report} alt="" draggable={false} />
          <img className="ob-sheet ob-sheet-chart" src={SHOWCASE[lang].chart} alt="" draggable={false} />
          <Glimpse icon={<ISpark size={15} />} tone="ink" title={o.cardAgentTitle} sub={o.cardAgentSub} tilt="agent" live />
          <Glimpse icon={<IDoc size={15} />} tone="blue" title={o.cardPdfTitle} sub={o.cardPdfSub} tilt="pdf" done />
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

function CopyLine({ text }: { text: string }) {
  const o = useT().onboarding;
  const [done, setDone] = useState(false);
  return (
    <div className="ob-cmd">
      <code>{text}</code>
      <button className="ob-icon-btn light" title={done ? o.copied : o.copy} onClick={() => { navigator.clipboard.writeText(text); setDone(true); }}>
        {done ? <ICheck size={13} /> : <ICopy size={13} />}
      </button>
    </div>
  );
}

function ProviderStep({ llms, detecting, picked, setPicked, onRedetect, onNext }: {
  llms: Llm[]; detecting: boolean; picked: string; setPicked: (id: string) => void;
  onRedetect: () => void; onNext: () => void;
}) {
  const t = useT();
  const o = t.onboarding;
  const [open, setOpen] = useState<string | null>(null);
  const signed = useSignedIn(llms);
  const ready = usableLlms(llms).filter((l) => signed[l.id] !== false);
  useEffect(() => { if (picked && signed[picked] === false) setPicked(''); }, [signed, picked]);
  return (
    <>
      <Heading title={o.llmTitle} description={o.llmSub} />
      <div className="ob-choose">
      <div className="ob-options" role="radiogroup" aria-label={o.llmTitle}>
        {detecting && llms.length === 0 && (
          <div className="ob-option static">
            <span className="ob-option-ic"><span className="spinner sm" /></span>
            <span className="ob-option-main"><span className="ob-option-title">{t.llm.detecting}</span></span>
          </div>
        )}
        {llms.filter((l) => l.id !== FREE_RUNTIME).map((l) => {
          const login = l.available && signed[l.id] === false;
          const ok = l.available && l.supported && !login;
          const guide = INSTALL[l.id];
          if (ok) {
            return (
              <button key={l.id} role="radio" aria-checked={picked === l.id} className={`ob-option ${picked === l.id ? 'on' : ''}`} title={l.path} onClick={() => setPicked(l.id)}>
                <span className="ob-option-ic"><LlmIcon id={l.id} size={18} /></span>
                <span className="ob-option-main">
                  <span className="ob-option-title">{l.name}</span>
                  <span className="ob-option-sub">{API_RUNTIMES.has(l.id) ? t.apiRuntime.ready : `${llmLine(l, t)} · ${o.installedHere}`}</span>
                </span>
                <RadioMark on={picked === l.id} />
              </button>
            );
          }
          return (
            <div key={l.id} className={`ob-option static col ${l.supported ? '' : 'off'}`}>
              <div className="ob-option-row">
                <span className="ob-option-ic"><LlmIcon id={l.id} size={18} /></span>
                <span className="ob-option-main">
                  <span className="ob-option-title">{l.name}{API_RUNTIMES.has(l.id) && <> <PoweredBy /></>}</span>
                  <span className="ob-option-sub">{API_RUNTIMES.has(l.id) ? l.hint : login ? `${o.installedHere} · ${o.notSignedIn.toLowerCase()}` : l.supported ? l.notice || o.notInstalled : t.llm.soon}</span>
                </span>
                {CONNECTABLE.has(l.id) && <ConnectRuntime id={l.id} installed={l.available} primary onDone={onRedetect} />}
                {API_RUNTIMES.has(l.id) && <ApiSetup id={l.id} configured={false} primary onDone={onRedetect} />}
                {l.supported && guide && !login && (
                  <button className="btn sm" onClick={() => setOpen(open === l.id ? null : l.id)}>
                    <IDownload size={13} /> {o.install}
                  </button>
                )}
              </div>
              {open === l.id && guide && (
                <div className="ob-install">
                  <ol>
                    <li>{o.installStep1}<CopyLine text={guide.cmd} /></li>
                    <li>{o.installStep2(l.id).split('`').map((part, i) => (i % 2 ? <code key={i}>{part}</code> : part))}</li>
                    <li>{o.installStep3}</li>
                  </ol>
                  <div className="ob-install-actions">
                    <button className="btn sm" disabled={detecting} onClick={onRedetect}>
                      {detecting ? <span className="spinner sm" /> : <IRefresh size={13} />} {o.recheck}
                    </button>
                    <button className="btn sm ghost" onClick={() => openUrl(guide.url)}>{o.guide} <IArrowRight size={12} /></button>
                  </div>
                </div>
              )}
            </div>
          );
        })}
      </div>
      <div className="ob-or" aria-hidden><span>{t.apiRuntime.or}</span></div>
      <FreeCard llm={llms.find((l) => l.id === FREE_RUNTIME)} picked={picked === FREE_RUNTIME} onPick={() => setPicked(FREE_RUNTIME)} />
      </div>
      {!detecting && !ready.length && picked !== FREE_RUNTIME && <p className="ob-note"><IInfo size={12} /> {o.llmNone}</p>}
      <div className="ob-foot">
        <button className={`btn lg ${picked ? 'primary' : ''}`} onClick={onNext}>
          {picked ? o.next : o.skip} {picked && <IArrowRight size={14} />}
        </button>
      </div>
    </>
  );
}

function UseStep({ onNext }: { onNext: () => void }) {
  const o = useT().onboarding;
  const s = useSettings();
  const [picked, setPicked] = useState<Set<string>>(new Set(s.useCases ?? []));
  const [other, setOther] = useState(s.useOther ?? '');
  const toggle = (id: string) => setPicked((x) => { const n = new Set(x); if (n.has(id)) n.delete(id); else n.add(id); return n; });
  const save = () => {
    updateSettings({ useCases: [...picked], useOther: picked.has('other') ? other.trim() : '' });
    onNext();
  };
  return (
    <>
      <Heading title={o.useTitle} description={o.useSub} />
      <div className="ob-grid">
        {USES.map((u) => (
          <button key={u} role="checkbox" aria-checked={picked.has(u)} className={`ob-tile ${picked.has(u) ? 'on' : ''}`} onClick={() => toggle(u)}>
            <span className="ob-tile-ic">{USE_ICON[u]}</span>
            <span className="ob-tile-label">{o.uses[u]}</span>
            <span className="ob-tile-check">{picked.has(u) && <ICheck size={11} />}</span>
          </button>
        ))}
      </div>
      {picked.has('other') && (
        <input className="ob-input" autoFocus placeholder={o.usePlaceholder} value={other} onChange={(e) => setOther(e.target.value)} />
      )}
      <div className="ob-foot">
        <button className={`btn lg ${picked.size ? 'primary' : ''}`} onClick={save}>
          {picked.size ? o.next : o.skip} {picked.size > 0 && <IArrowRight size={14} />}
        </button>
      </div>
    </>
  );
}

const SHOW_EVERY = 420;

function PrepareStep({ llm, onBack, onDone, finishing }: { llm: string; onBack: () => void; onDone: () => void; finishing: boolean }) {
  const o = useT().onboarding;
  const [items, setItems] = useState<SetupItem[] | null>(null);
  const [shown, setShown] = useState(0);
  const [error, setError] = useState('');
  const run = () => {
    setItems(null); setShown(0); setError('');
    setupApi.prepare(llm).then(setItems).catch((e) => setError(String(e)));
  };
  useEffect(run, [llm]);
  useEffect(() => {
    if (!items || shown >= items.length) return;
    const id = setTimeout(() => setShown((n) => n + 1), SHOW_EVERY);
    return () => clearTimeout(id);
  }, [items, shown]);
  const done = !!items && shown >= items.length;
  const missing = done ? items!.filter((i) => i.status === 'missing') : [];
  const rows = items ?? [];
  return (
    <>
      <Heading
        title={done ? (missing.length ? o.prepareWarn : o.prepareDone) : o.preparing}
        description={done ? (missing.length ? o.prepareWarnSub : o.prepareDoneSub) : o.preparingSub}
      />
      <div className="ob-checks">
        {(items ? rows : Object.keys(o.checks).map((id) => ({ id, status: 'ok', detail: '' } as SetupItem))).map((it, i) => {
          const state = !items || i > shown ? 'wait' : i === shown ? 'run' : it.status;
          return (
            <div key={it.id} className={`ob-check ${state}`}>
              <span className="ob-check-dot">
                {state === 'run' && <span className="spinner sm" />}
                {(state === 'ok' || state === 'fixed') && <ICheck size={11} />}
                {state === 'missing' && <IInfo size={11} />}
              </span>
              <span className="ob-option-main">
                <span className="ob-check-title">{o.checks[it.id as keyof typeof o.checks] ?? it.id}</span>
                {state !== 'wait' && state !== 'run' && (
                  <span className="ob-option-sub">
                    {o.checkNote[it.id] && state !== 'missing' ? o.checkNote[it.id] : state === 'fixed' ? o.fixed(it.detail) : state === 'missing' ? o.missingHint[it.id as keyof typeof o.missingHint] ?? '' : it.detail}
                  </span>
                )}
                {state === 'missing' && it.id === 'latex' && <CopyLine text="brew install tectonic" />}
              </span>
              {state === 'missing' && it.id === 'llm' && <button className="btn sm" onClick={onBack}>{o.pickAgain}</button>}
            </div>
          );
        })}
      </div>
      {error && <p className="ob-note"><IInfo size={12} /> {error}</p>}
      <div className="ob-foot">
        <button className="btn primary lg" disabled={!done || finishing} onClick={onDone}>{o.enter} <IArrowRight size={14} /></button>
        {done && missing.length > 0 && <button className="btn lg" onClick={run}><IRefresh size={13} /> {o.recheck}</button>}
      </div>
    </>
  );
}

export default function Onboarding({ llms, detecting, onRedetect, onFinish }: {
  llms: Llm[]; detecting: boolean; onRedetect: () => void; onFinish: (intent: OnboardingIntent) => void;
}) {
  const t = useT();
  const o = t.onboarding;
  const { account, signingIn } = useAccount();
  const settings = useSettings();
  const [step, setStep] = useState<Step>('welcome');
  const [finishing, setFinishing] = useState(false);
  const ready = usableLlms(llms);
  const [picked, setPickedRaw] = useState('');
  const chosen = useRef(false);
  const setPicked = (id: string) => { chosen.current = !!id; setPickedRaw(id); };
  useEffect(() => {
    if (picked && (chosen.current || ready.some((l) => l.id === picked))) return;
    const saved = ready.find((l) => l.id === settings.llm);
    setPickedRaw((saved ?? ready[0])?.id ?? '');
  }, [llms]);
  const busy = !!signingIn || finishing;

  const finish = async () => {
    setFinishing(true);
    try {
      await finishOnboarding();
      onFinish(null);
    } finally {
      setFinishing(false);
    }
  };

  if (step === 'welcome') return <Welcome onStart={() => setStep('llm')} />;

  const index = STEPS.indexOf(step);
  const next = () => setStep(STEPS[index + 1]);
  const back = () => setStep(index <= 0 ? 'welcome' : STEPS[index - 1]);
  const firstName = account?.name?.trim().split(/\s+/).pop() || '';
  const needsAccount = picked === FREE_RUNTIME && !account;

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
                <ProviderStep
                  llms={llms} detecting={detecting} picked={picked} setPicked={setPicked} onRedetect={onRedetect}
                  onNext={() => { if (picked) updateSettings({ llm: picked }); next(); }}
                />
              )}

              {step === 'use' && <UseStep onNext={next} />}

              {step === 'account' && (
                <>
                  <Heading
                    title={account ? o.signedIn(firstName || account.email || '') : o.accountTitle}
                    description={account ? t.account.why : needsAccount ? o.accountFreeSub : o.accountSub}
                  />
                  <div className="ob-account">{account ? <AccountCard account={account} /> : <SignInButtons />}</div>
                  <div className="ob-foot">
                    {account
                      ? <button className="btn primary lg" onClick={next}>{o.next} <IArrowRight size={14} /></button>
                      : needsAccount
                        ? <button className="btn lg" disabled={busy} onClick={() => setStep('llm')}><IArrowLeft size={14} /> {o.pickOtherLlm}</button>
                        : <button className="btn lg" disabled={busy} onClick={next}>{o.skip}</button>}
                  </div>
                </>
              )}

              {step === 'prepare' && <PrepareStep llm={picked} onBack={() => setStep('llm')} onDone={finish} finishing={finishing} />}
            </div>
          </div>
        </main>
      </div>
    </div>
  );
}
