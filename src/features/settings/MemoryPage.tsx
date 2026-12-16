import { useEffect, useRef, useState } from 'react';
import { memoryApi } from '../../shared/api/client';
import { useT } from '../../shared/i18n';
import { releaseMemory, useTabStats } from '../../shared/memory';
import { MEMORY_LIMITS, MEMORY_MODES, POLICIES } from '../../shared/memoryPolicy';
import { updateSettings, useSettings } from '../../shared/settings';
import type { MemoryUsage } from '../../shared/types';
import { ICheck, IMemory, IRestore } from '../../shared/ui/Icons';
import { Card, RadioMark, Row, Section } from './parts';

const REFRESH_MS = 2000;
const SETTLE_MS = 8000;
const MB = 1024 * 1024;
const WORTH_SAYING = 10 * MB;

const size = (bytes: number) => (bytes >= 1024 * MB ? `${(bytes / 1024 / MB).toFixed(2)} GB` : `${Math.round(bytes / MB)} MB`);

type Freeing = { from: number; freed: number | null };

export default function MemoryPage() {
  const s = useT().settings;
  const { memory = 'balanced', memoryLimit = 0 } = useSettings();
  const tabs = useTabStats();
  const [usage, setUsage] = useState<MemoryUsage | null | undefined>(undefined);
  const [freeing, setFreeing] = useState<Freeing | null>(null);
  const settle = useRef(0);

  useEffect(() => {
    let alive = true;
    let timer = 0;
    const look = async () => {
      const next = await memoryApi.usage().catch(() => null);
      if (!alive) return;
      setUsage(next);
      timer = window.setTimeout(() => void look(), REFRESH_MS);
    };
    void look();
    return () => { alive = false; window.clearTimeout(timer); window.clearTimeout(settle.current); };
  }, []);

  const free = () => {
    const from = usage?.total ?? 0;
    setFreeing({ from, freed: null });
    releaseMemory();
    settle.current = window.setTimeout(() => {
      memoryApi.usage().catch(() => null).then((after) => {
        if (after) setUsage(after);
        setFreeing({ from, freed: after ? from - after.total : 0 });
      });
    }, SETTLE_MS);
  };

  const working = freeing !== null && freeing.freed === null;
  const result = freeing?.freed == null ? null : freeing.freed >= WORTH_SAYING ? s.memoryFreed(size(freeing.freed)) : s.memoryFreedNone;

  return (
    <>
      <Section title={s.memoryNow} description={s.memoryNowHint} action={usage ? <span className="st-mem-total">{size(usage.total)}</span> : undefined}>
        <Card>
          {!usage && <Row icon={usage === undefined ? <span className="spinner sm" /> : <IMemory size={16} />} label={usage === undefined ? s.memoryMeasuring : s.memoryNone} />}
          {usage?.parts.map((p) => (
            <Row
              key={p.part}
              label={s.memoryPart[p.part]}
              hint={<>{s.memoryPartHint[p.part]}<span className="st-mem-track" aria-hidden="true"><span style={{ width: `${(p.bytes / usage.total) * 100}%` }} /></span></>}
            >
              <span className="st-value mono">{size(p.bytes)}</span>
            </Row>
          ))}
        </Card>
      </Section>
      <Section>
        <Card>
          <Row icon={<IMemory size={16} />} label={s.memoryTabs} hint={s.memoryTabsHint(tabs.awake, tabs.asleep, tabs.held)}>
            <span className="st-value mono">{tabs.open}</span>
          </Row>
          <Row icon={result && freeing!.freed! >= WORTH_SAYING ? <ICheck size={16} /> : <IRestore size={16} />} label={s.memoryFree} hint={<span role="status">{result ?? s.memoryFreeHint}</span>}>
            <button className="btn sm" disabled={working} onClick={free}>
              {working && <span className="spinner sm" />} {working ? s.memoryFreeing : s.memoryFree}
            </button>
          </Row>
        </Card>
      </Section>
      <Section title={s.memoryMode} description={s.memoryModeHint}>
        <Card>
          <div role="radiogroup" aria-label={s.memoryMode}>
            {MEMORY_MODES.map((m) => (
              <Row key={m} label={s.memoryModes[m]} hint={s.memoryModeText(POLICIES[m].liveTabs, POLICIES[m].idleMs / 60_000)} on={memory === m} onClick={() => updateSettings({ memory: m })}>
                <RadioMark on={memory === m} />
              </Row>
            ))}
          </div>
        </Card>
        <Card>
          <Row label={s.memoryLimit} hint={s.memoryLimitHint}>
            <select className="st-select" aria-label={s.memoryLimit} value={memoryLimit} onChange={(e) => updateSettings({ memoryLimit: Number(e.target.value) })}>
              {MEMORY_LIMITS.map((m) => <option key={m} value={m}>{m ? `${m / 1024} GB` : s.memoryLimitOff}</option>)}
            </select>
          </Row>
        </Card>
      </Section>
    </>
  );
}
