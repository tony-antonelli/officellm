import { useEffect, useState } from 'react';
import { openUrl } from '@tauri-apps/plugin-opener';
import { chatApi } from '../../shared/api/client';
import { onRuntimeProgress } from '../../shared/api/events';
import { useT } from '../../shared/i18n';
import type { ApiPreset, ApiProtocol, ApiProvider, ApiProviders, ApiProviderView, RuntimeProgress } from '../../shared/types';
import HelpTip from '../../shared/ui/HelpTip';
import { IArrowLeft, ICheck, IClose, IEdit, IInfo, IKey, IOutward, IPlus, IRefresh, ITrash } from '../../shared/ui/Icons';
import { LlmIcon } from '../../shared/ui/LlmIcon';
import { ProviderIcon } from '../../shared/ui/ProviderIcon';
import { useAccount } from '../../shared/account';

export const API_RUNTIMES = new Set(['apikey', 'ollama']);
export const FREE_RUNTIME = 'free';

export function useFreeEnable(onReady: () => void) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const { pct, reset } = useProgress(FREE_RUNTIME);
  const enable = async () => {
    setBusy(true);
    setError('');
    try {
      await chatApi.freeEnable();
      onReady();
    } catch (e) {
      setError(message(e));
    } finally {
      setBusy(false);
      reset();
    }
  };
  return { busy, error, pct, enable };
}

export function FreeEnable({ onReady }: { onReady?: () => void }) {
  const a = useT().apiRuntime;
  const f = useFreeEnable(onReady ?? (() => {}));
  return (
    <button className="btn sm" disabled={f.busy} title={f.error || undefined} onClick={() => void f.enable()}>
      {f.busy && <span className="spinner sm" />} {f.busy ? (f.pct !== null ? a.download(f.pct) : a.saving) : a.freeEnable}
    </button>
  );
}

export function FreeCard({ llm, picked, onPick }: { llm: { available: boolean } | undefined; picked: boolean; onPick: () => void }) {
  const a = useT().apiRuntime;
  const f = useFreeEnable(onPick);
  const { account } = useAccount();
  const go = () => { if (llm?.available) onPick(); else void f.enable(); };
  return (
    <div className={`ob-free ${picked ? 'on' : ''}`}>
      <LlmIcon id={FREE_RUNTIME} size={36} />
      <div className="ob-free-title">{a.freeTitle} <PoweredBy /></div>
      {!account && <span className="ob-free-tag">{a.needSignIn}</span>}
      <p className="ob-free-sub">{a.freeSub}</p>
      <button className={`btn ${picked ? '' : 'primary'}`} disabled={f.busy || picked} onClick={go}>
        {f.busy && <span className="spinner sm" />}
        <span className="ellipsis">{f.busy ? (f.pct !== null ? a.downloadShort(f.pct) : a.preparing) : picked ? <><ICheck size={13} /> {a.freePicked}</> : a.freeUse}</span>
      </button>
      {f.busy && <span className="ob-free-bar"><span style={{ width: `${f.pct ?? 4}%` }} /></span>}
      {f.error && <div className="api-error">{f.error}</div>}
    </div>
  );
}

export function useApiProviders(enabled: boolean, stamp: unknown) {
  const [list, setList] = useState<ApiProviderView[]>([]);
  useEffect(() => {
    if (!enabled) { setList([]); return; }
    let alive = true;
    chatApi.apiProviders()
      .then((d) => { if (alive) setList(d.providers.filter((p) => p.hasKey && p.models.length)); })
      .catch(() => { if (alive) setList([]); });
    return () => { alive = false; };
  }, [enabled, stamp]);
  return list;
}

export function providerOf(model: string | null, list: ApiProviderView[]) {
  const id = model?.split('/')[0];
  return list.find((p) => p.id === id) ?? list[0] ?? null;
}

export function PoweredBy() {
  const a = useT().apiRuntime;
  return <HelpTip label={a.poweredLabel} icon={<IInfo size={13} />}>{a.poweredBy}</HelpTip>;
}

export default function ApiSetup({ id, configured, primary, onDone }: { id: string; configured: boolean; primary?: boolean; onDone: () => void }) {
  const a = useT().apiRuntime;
  const [open, setOpen] = useState(false);
  const close = (changed: boolean) => { setOpen(false); if (changed) onDone(); };
  return (
    <>
      <button className={`btn sm ${primary && !configured ? 'primary' : ''}`} onClick={() => setOpen(true)}>
        {configured ? a.change : id === 'ollama' ? a.setupOllama : a.setupKey}
      </button>
      {open && (id === 'ollama' ? <OllamaDialog onClose={close} /> : <ProvidersDialog onClose={close} />)}
    </>
  );
}

const message = (e: unknown) => String((e as { message?: string })?.message ?? e);

function useProgress(id: string) {
  const [progress, setProgress] = useState<RuntimeProgress | null>(null);
  useEffect(() => onRuntimeProgress((p) => { if (p.id === id) setProgress(p); }), [id]);
  const pct = progress?.stage === 'download' && progress.total ? Math.floor((progress.done / progress.total) * 100) : null;
  return { pct, reset: () => setProgress(null) };
}

function Modal({ busy, onClose, children, wide }: { busy?: boolean; onClose: () => void; children: React.ReactNode; wide?: boolean }) {
  return (
    <div className="modal-back" onMouseDown={(e) => { if (e.target === e.currentTarget && !busy) onClose(); }}>
      <div className={`modal api-modal ${wide ? 'wide' : ''}`} role="dialog" aria-labelledby="api-title">{children}</div>
    </div>
  );
}

function Head({ icon, title, sub, onBack }: { icon: React.ReactNode; title: string; sub?: string; onBack?: () => void }) {
  const a = useT().apiRuntime;
  return (
    <div className="api-head">
      {onBack && <button className="btn ghost sm api-back" aria-label={a.back} title={a.back} onClick={onBack}><IArrowLeft size={14} /></button>}
      {icon}
      <div>
        <div className="modal-title" id="api-title">{title}</div>
        {sub && <div className="modal-sub">{sub}</div>}
      </div>
      <span className="grow" />
      <PoweredBy />
    </div>
  );
}

type View = { kind: 'list' } | { kind: 'pick' } | { kind: 'edit'; draft: ApiProvider; hasKey: boolean };

const blank = (p: ApiPreset | null, protocol: ApiProtocol = 'openai'): ApiProvider => ({
  id: '', preset: p?.id ?? '', name: '', protocol: p?.protocol ?? protocol, baseUrl: p?.baseUrl ?? '', models: p?.model ? [p.model] : [],
});

export function ApiProviderList({ stamp, onChanged }: { stamp: unknown; onChanged: () => void }) {
  const a = useT().apiRuntime;
  const [list, setList] = useState<ApiProviderView[]>([]);
  const [open, setOpen] = useState<string | null>(null);
  const load = () => chatApi.apiProviders().then((d) => setList(d.providers)).catch(() => setList([]));
  useEffect(() => { void load(); }, [stamp]);
  if (!list.length) return null;
  return (
    <div className="prov-sub-list">
      {list.map((p) => (
        <div key={p.id} className="prov-sub-row">
          <ProviderIcon preset={p.preset} size={18} />
          <div className="prov-main">
            <div className="prov-name">{p.label}{!p.preset && <span className="prov-badge">{p.protocol === 'anthropic' ? a.protocolAnthropic : a.protocolOpenai}</span>}</div>
            <div className="prov-sub">{p.models.join(' · ')}{!p.hasKey && <span className="prov-warn"> · <IKey size={11} /> {a.notSet}</span>}</div>
          </div>
          <button className="btn ghost sm" onClick={() => setOpen(p.id)}><IEdit size={13} /> {a.edit}</button>
        </div>
      ))}
      <div className="prov-sub-row add">
        <button className="btn ghost sm" onClick={() => setOpen('pick')}><IPlus size={13} /> {a.addProvider}</button>
      </div>
      {open && <ProvidersDialog start={open} onClose={(changed) => { setOpen(null); void load(); if (changed) onChanged(); }} />}
    </div>
  );
}

function ProvidersDialog({ onClose, start }: { onClose: (changed: boolean) => void; start?: string }) {
  const t = useT();
  const a = t.apiRuntime;
  const [data, setData] = useState<ApiProviders | null>(null);
  const [view, setView] = useState<View>({ kind: 'list' });
  const [changed, setChanged] = useState(false);
  const [error, setError] = useState('');
  const [asking, setAsking] = useState('');
  const [busy, setBusy] = useState(false);

  const reload = () => chatApi.apiProviders().then((d) => { setData(d); return d; });
  useEffect(() => {
    reload().then((d) => {
      const p = d.providers.find((x) => x.id === start);
      if (p) setView({ kind: 'edit', draft: p, hasKey: p.hasKey });
      else if (start === 'pick' || !d.providers.length) setView({ kind: 'pick' });
    }).catch((e) => setError(message(e)));
  }, []);

  const done = () => onClose(changed);
  const presetOf = (id: string) => data?.presets.find((p) => p.id === id) ?? null;

  if (view.kind === 'edit') {
    return (
      <ProviderForm
        draft={view.draft}
        hasKey={view.hasKey}
        preset={presetOf(view.draft.preset)}
        onBack={() => setView(data?.providers.length ? { kind: 'list' } : { kind: 'pick' })}
        onClose={done}
        onSaved={() => { setChanged(true); void reload(); setView({ kind: 'list' }); }}
      />
    );
  }

  if (view.kind === 'pick') {
    return (
      <Modal onClose={done} wide>
        <Head icon={<LlmIcon id="apikey" size={28} />} title={a.pickTitle} sub={a.pickSub} onBack={data?.providers.length ? () => setView({ kind: 'list' }) : undefined} />
        <div className="prov-grid">
          {(data?.presets ?? []).map((p) => (
            <button key={p.id} className="prov-tile" onClick={() => setView({ kind: 'edit', draft: blank(p), hasKey: false })}>
              <ProviderIcon preset={p.id} size={22} />
              <span>{p.name}</span>
            </button>
          ))}
          <button className="prov-tile custom" onClick={() => setView({ kind: 'edit', draft: blank(null), hasKey: false })}>
            <ProviderIcon preset="" size={22} />
            <span>{a.custom}<small>{a.customSub}</small></span>
          </button>
        </div>
        {error && <div className="api-error">{error}</div>}
        <div className="modal-foot">
          <span className="grow" />
          <button className="btn" onClick={done}>{data?.providers.length ? a.done : t.common.cancel}</button>
        </div>
      </Modal>
    );
  }

  const remove = async (id: string) => {
    if (asking !== id) { setAsking(id); return; }
    setBusy(true);
    try {
      await chatApi.apiProviderRemove(id);
      setChanged(true);
      const d = await reload();
      if (!d.providers.length) setView({ kind: 'pick' });
    } catch (e) {
      setError(message(e));
    } finally {
      setAsking('');
      setBusy(false);
    }
  };

  return (
    <Modal onClose={done} busy={busy}>
      <Head icon={<LlmIcon id="apikey" size={28} />} title={a.providersTitle} sub={a.providersSub} />
      <div className="prov-list">
        {(data?.providers ?? []).map((p) => (
          <div key={p.id} className="prov-row">
            <ProviderIcon preset={p.preset} size={22} />
            <div className="prov-main">
              <div className="prov-name">{p.label}{!p.preset && <span className="prov-badge">{p.protocol === 'anthropic' ? a.protocolAnthropic : a.protocolOpenai}</span>}</div>
              <div className="prov-sub">{p.models[0]}{p.models.length > 1 && ` · ${a.moreModels(p.models.length - 1)}`}{!p.hasKey && <span className="prov-warn"> · <IKey size={11} /> {a.notSet}</span>}</div>
            </div>
            <button className="btn ghost sm" onClick={() => setView({ kind: 'edit', draft: p, hasKey: p.hasKey })}><IEdit size={13} /> {a.edit}</button>
            <button className={`btn ghost sm ${asking === p.id ? 'danger-text' : ''}`} disabled={busy} onClick={() => void remove(p.id)} onBlur={() => setAsking('')} aria-label={a.remove} title={a.remove}>
              <ITrash size={13} />{asking === p.id && ` ${a.removeAsk}`}
            </button>
          </div>
        ))}
      </div>
      {error && <div className="api-error">{error}</div>}
      <div className="modal-foot">
        <button className="btn ghost" onClick={() => setView({ kind: 'pick' })}><IPlus size={13} /> {a.addProvider}</button>
        <span className="grow" />
        <button className="btn primary" onClick={done}>{a.done}</button>
      </div>
    </Modal>
  );
}

function ProviderForm({ draft, hasKey, preset, onBack, onClose, onSaved }: {
  draft: ApiProvider; hasKey: boolean; preset: ApiPreset | null; onBack: () => void; onClose: () => void; onSaved: () => void;
}) {
  const a = useT().apiRuntime;
  const custom = !preset;
  const [name, setName] = useState(draft.name);
  const [protocol, setProtocol] = useState<ApiProtocol>(draft.protocol);
  const [baseUrl, setBaseUrl] = useState(draft.baseUrl);
  const [key, setKey] = useState('');
  const [models, setModels] = useState<string[]>(draft.models);
  const [typed, setTyped] = useState('');
  const [found, setFound] = useState<string[]>([]);
  const [listing, setListing] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const { pct, reset } = useProgress('apikey');
  const keyed = !!key.trim() || hasKey;

  const list = async () => {
    setListing(true);
    setError('');
    try {
      const names = await chatApi.apiProviderModels(protocol, baseUrl.trim(), key.trim() || undefined, draft.id || undefined);
      setFound(names);
      if (!models.length && names.length) setTyped(names[0]);
    } catch (e) {
      setFound([]);
      setError(message(e));
    } finally {
      setListing(false);
    }
  };
  useEffect(() => { if (hasKey && baseUrl.trim()) void list(); }, []);

  const add = (m = typed) => {
    const v = m.trim();
    if (v && !models.includes(v)) setModels([...models, v]);
    setTyped('');
  };

  const save = async () => {
    const all = typed.trim() && !models.includes(typed.trim()) ? [...models, typed.trim()] : models;
    setBusy(true);
    setError('');
    try {
      await chatApi.apiProviderSave({ ...draft, name: custom ? name.trim() : draft.name, protocol, baseUrl: baseUrl.trim(), models: all }, key.trim() || undefined);
      onSaved();
    } catch (e) {
      setError(message(e));
      setBusy(false);
      reset();
    }
  };

  const ready = keyed && !!baseUrl.trim() && (models.length > 0 || !!typed.trim()) && (!custom || !!name.trim());
  const title = custom ? (name.trim() || a.custom) : preset!.name;

  return (
    <Modal onClose={onClose} busy={busy}>
      <Head icon={<ProviderIcon preset={draft.preset} size={28} />} title={title} sub={custom ? a.customSub : undefined} onBack={busy ? undefined : onBack} />

      {custom && (
        <>
          <label className="field">
            <span>{a.name}</span>
            <input value={name} placeholder={a.namePlaceholder} onChange={(e) => setName(e.target.value)} autoFocus />
          </label>
          <div className="field">
            <span>{a.protocol}</span>
            <div className="api-seg" role="radiogroup" aria-label={a.protocol}>
              {(['openai', 'anthropic'] as const).map((p) => (
                <button key={p} type="button" role="radio" aria-checked={protocol === p} className={protocol === p ? 'on' : ''} onClick={() => setProtocol(p)}>
                  <ProviderIcon preset={p} size={14} /> {p === 'openai' ? a.protocolOpenai : a.protocolAnthropic}
                </button>
              ))}
            </div>
          </div>
          <label className="field">
            <span>{a.baseUrl}</span>
            <input value={baseUrl} spellCheck={false} placeholder={protocol === 'anthropic' ? 'https://api.anthropic.com/v1' : a.baseUrlHint} onChange={(e) => setBaseUrl(e.target.value)} />
          </label>
        </>
      )}

      <label className="field">
        <span className="api-model-label">
          <IKey size={13} /> {a.key}
          <span className="grow" />
          {preset?.keyUrl && <button type="button" className="btn ghost sm" onClick={() => void openUrl(preset.keyUrl)}>{a.getKey} <IOutward size={11} /></button>}
        </span>
        <input type="password" value={key} spellCheck={false} autoComplete="off" autoFocus={!custom} placeholder={hasKey ? a.keySaved : a.keyPlaceholder} onChange={(e) => setKey(e.target.value)} />
      </label>

      <div className="field">
        <span className="api-model-label">
          {a.models}
          <span className="grow" />
          <button type="button" className="btn ghost sm" disabled={listing || !baseUrl.trim() || !keyed} onClick={() => void list()}>
            {listing ? <span className="spinner sm" /> : <IRefresh size={12} />} {listing ? a.loading : a.loadModels}
          </button>
        </span>
        {models.length > 0 && (
          <div className="api-chips">
            {models.map((m, i) => (
              <span key={m} className="api-chip">
                {m}{i === 0 && <em>{a.defaultModel}</em>}
                <button type="button" aria-label={a.remove} onClick={() => setModels(models.filter((x) => x !== m))}><IClose size={10} /></button>
              </span>
            ))}
          </div>
        )}
        <div className="api-add">
          <input list="api-found" value={typed} spellCheck={false} placeholder={a.modelPlaceholder}
            onChange={(e) => { const v = e.target.value; if (found.includes(v)) add(v); else setTyped(v); }}
            onKeyDown={(e) => { if (e.key === 'Enter') { e.preventDefault(); add(); } }} />
          <button type="button" className="btn sm" disabled={!typed.trim()} onClick={() => add()}><IPlus size={12} /> {a.addModel}</button>
          <datalist id="api-found">{found.filter((m) => !models.includes(m)).map((m) => <option key={m} value={m} />)}</datalist>
        </div>
        <div className="api-hint"><IInfo size={12} /> {a.modelsHint}</div>
      </div>

      {!custom && (
        <details className="field api-adv">
          <summary>{a.advanced}</summary>
          <input value={baseUrl} spellCheck={false} onChange={(e) => setBaseUrl(e.target.value)} />
        </details>
      )}

      {error && <div className="api-error">{error}</div>}

      <div className="modal-foot">
        <span className="grow" />
        <button className="btn" disabled={busy} onClick={onBack}>{a.back}</button>
        <button className="btn primary" disabled={!ready || busy} onClick={() => void save()}>
          {busy && <span className="spinner sm" />} {busy ? (pct !== null ? a.download(pct) : a.saving) : a.save}
        </button>
      </div>
    </Modal>
  );
}

function OllamaDialog({ onClose }: { onClose: (changed: boolean) => void }) {
  const a = useT().apiRuntime;
  const t = useT();
  const [baseUrl, setBaseUrl] = useState('');
  const [model, setModel] = useState('');
  const [models, setModels] = useState<string[]>([]);
  const [listing, setListing] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const { pct, reset } = useProgress('ollama');

  const list = async (url: string) => {
    setListing(true);
    setError('');
    try {
      const names = await chatApi.ollamaModels(url);
      setModels(names);
      setModel((m) => m || names[0] || '');
      if (!names.length) setError(a.noModels);
    } catch (e) {
      setModels([]);
      setError(message(e));
    } finally {
      setListing(false);
    }
  };

  useEffect(() => {
    chatApi.ollamaSetup().then((s) => {
      setBaseUrl(s.baseUrl);
      setModel(s.model);
      void list(s.baseUrl);
    }).catch((e) => setError(message(e)));
  }, []);

  const save = async () => {
    setBusy(true);
    setError('');
    try {
      await chatApi.ollamaSave({ baseUrl: baseUrl.trim(), model: model.trim() });
      onClose(true);
    } catch (e) {
      setError(message(e));
      setBusy(false);
      reset();
    }
  };

  return (
    <Modal onClose={() => onClose(false)} busy={busy}>
      <Head icon={<LlmIcon id="ollama" size={28} />} title={a.titleOllama} sub={a.subOllama} />
      <label className="field">
        <span>{a.ollamaUrl}</span>
        <input value={baseUrl} spellCheck={false} placeholder="http://localhost:11434" onChange={(e) => setBaseUrl(e.target.value)} />
      </label>
      <div className="field">
        <span className="api-model-label">
          {a.model}
          <span className="grow" />
          <button type="button" className="btn ghost sm" disabled={listing} onClick={() => void list(baseUrl)}>
            {listing ? <span className="spinner sm" /> : <IRefresh size={12} />} {listing ? a.loading : a.loadModels}
          </button>
        </span>
        <input list="ollama-models" value={model} spellCheck={false} placeholder={a.modelPlaceholder} onChange={(e) => setModel(e.target.value)} />
        <datalist id="ollama-models">{models.map((m) => <option key={m} value={m} />)}</datalist>
        <div className="api-hint"><IInfo size={12} /> {a.ollamaTip}</div>
      </div>
      {error && <div className="api-error">{error}</div>}
      <div className="modal-foot">
        <button className="btn ghost" onClick={() => void openUrl('https://ollama.com/download')}>{a.getOllama}</button>
        <span className="grow" />
        <button className="btn" disabled={busy} onClick={() => onClose(false)}>{t.common.cancel}</button>
        <button className="btn primary" disabled={!model.trim() || busy} onClick={() => void save()}>
          {busy && <span className="spinner sm" />} {busy ? (pct !== null ? a.download(pct) : a.saving) : a.saveOllama}
        </button>
      </div>
    </Modal>
  );
}
