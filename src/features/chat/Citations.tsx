import { useEffect, useRef, useState, type RefObject } from 'react';
import { createPortal } from 'react-dom';
import { projectsApi } from '../../shared/api/client';
import { useT } from '../../shared/i18n';
import type { CiteCheck, CiteRequest } from '../../shared/types';
import { IClose } from '../../shared/ui/Icons';

export type CiteHit = CiteRequest & { check: CiteCheck | null };
type Open = CiteHit & { x: number; y: number };

const known = new Map<string, Map<string, CiteCheck>>();
const keyOf = (c: CiteRequest) => `${c.src}\u0000${c.loc}\u0000${c.quote}`;
const readCite = (el: HTMLElement): CiteRequest => ({ src: el.dataset.src ?? '', loc: el.dataset.loc ?? '', quote: el.dataset.quote ?? '' });
export const inProject = (c: CiteCheck) => !!c.rel && !/\.(pdf|docx)$/i.test(c.rel);
const state = (c: CiteCheck | undefined) => (!c ? 'wait' : c.ok ? 'ok' : c.found ? 'bad' : 'missing');

export function useCitations(path: string, root: RefObject<HTMLElement | null>, onJump?: (hit: CiteHit) => void) {
  const [open, setOpen] = useState<Open | null>(null);
  const jump = useRef(onJump);
  jump.current = onJump;
  useEffect(() => {
    const host = root.current;
    if (!host) return;
    const seen = known.get(path) ?? new Map<string, CiteCheck>();
    known.set(path, seen);
    const asking = new Set<string>();
    let timer = 0;
    let live = true;
    const scan = () => {
      const need = new Map<string, CiteRequest>();
      host.querySelectorAll<HTMLElement>('button.cite').forEach((el) => {
        const c = readCite(el);
        const k = keyOf(c);
        el.dataset.v = state(seen.get(k));
        if (!seen.has(k) && !asking.has(k)) need.set(k, c);
      });
      if (!need.size) return;
      const keys = [...need.keys()];
      keys.forEach((k) => asking.add(k));
      projectsApi.verifyCitations(path, [...need.values()])
        .then((res) => { keys.forEach((k, i) => { if (res[i]) seen.set(k, res[i]); }); })
        .catch(() => {})
        .finally(() => { keys.forEach((k) => asking.delete(k)); if (live) schedule(); });
    };
    const schedule = () => { window.clearTimeout(timer); timer = window.setTimeout(scan, 250); };
    const watch = new MutationObserver(schedule);
    watch.observe(host, { childList: true, subtree: true });
    schedule();
    const click = (e: MouseEvent) => {
      const el = (e.target as HTMLElement).closest<HTMLElement>('button.cite');
      if (!el) return;
      e.preventDefault();
      const c = readCite(el);
      const r = el.getBoundingClientRect();
      const check = seen.get(keyOf(c)) ?? null;
      if (check?.found) {
        jump.current?.({ ...c, check });
        el.classList.remove('jumped');
        void el.offsetWidth;
        el.classList.add('jumped');
      }
      if (check?.ok && inProject(check)) return setOpen(null);
      setOpen({ ...c, check, x: r.left, y: r.bottom + 6 });
    };
    host.addEventListener('click', click);
    return () => { live = false; watch.disconnect(); window.clearTimeout(timer); host.removeEventListener('click', click); };
  }, [path]);
  return { open, close: () => setOpen(null) };
}

export function CitePopover({ open, onClose, onOpen }: { open: Open | null; onClose: () => void; onOpen: (hit: CiteHit) => void }) {
  const t = useT();
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    const away = (e: MouseEvent) => { if (!box.current?.contains(e.target as Node) && !(e.target as HTMLElement).closest('button.cite')) onClose(); };
    const key = (e: KeyboardEvent) => { if (e.key === 'Escape') onClose(); };
    window.addEventListener('mousedown', away);
    window.addEventListener('keydown', key);
    return () => { window.removeEventListener('mousedown', away); window.removeEventListener('keydown', key); };
  }, [open]);
  if (!open) return null;
  const c = open.check;
  const v = state(c ?? undefined);
  const where = c?.page ? t.learn.page(c.page) : c?.line ? t.learn.line(c.line) : open.loc;
  const left = Math.min(open.x, window.innerWidth - 340);
  const top = Math.min(open.y, window.innerHeight - 220);
  return createPortal(
    <div ref={box} className="cite-pop" style={{ left, top }} role="dialog">
      <div className="cite-pop-head">
        <span className="ellipsis" title={c?.file || open.src}>{c?.name || open.src}</span>
        {where && <span className="cite-pop-where">{where}</span>}
        <button className="icon-btn xs" title={t.common.close} onClick={onClose}><IClose size={12} /></button>
      </div>
      <blockquote>{open.quote}</blockquote>
      <div className={`cite-pop-state ${v}`}>
        {v === 'ok' ? t.learn.verified : v === 'bad' ? t.learn.unverified : v === 'missing' ? t.learn.missing : t.learn.checking}
      </div>
      {c?.found && (
        <button className="btn sm" onClick={() => { onOpen(open); onClose(); }}>
          {c.rel ? t.learn.open : t.learn.openFile}
        </button>
      )}
    </div>,
    document.body,
  );
}
