import { useEffect, useLayoutEffect, useMemo, useRef, useState, type JSX } from 'react';
import { createPortal } from 'react-dom';
import { useT } from '../../shared/i18n';
import type { Bucket } from './filter';
import './format.css';

const LIMIT = 500;

export default function FilterMenu({ x, y, buckets, hidden, canSort, canApply, onSort, onApply, onClose }: {
  x: number; y: number;
  buckets: Bucket[]; hidden: string[];
  canSort: boolean; canApply: boolean;
  onSort: (descending: boolean) => void;
  onApply: (hidden: string[]) => void;
  onClose: () => void;
}): JSX.Element {
  const s = useT().sheets;
  const [query, setQuery] = useState('');
  const [draft, setDraft] = useState(() => new Set(hidden));
  const menu = useRef<HTMLFormElement>(null);
  const search = useRef<HTMLInputElement>(null);
  const all = useRef<HTMLInputElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const matches = useMemo(() => {
    const term = query.trim().toLocaleLowerCase();
    return term ? buckets.filter(({ value }) => (value || s.filterBlank).toLocaleLowerCase().includes(term)) : buckets;
  }, [buckets, query, s.filterBlank]);
  const shown = useMemo(() => matches.slice(0, LIMIT), [matches]);
  const checked = shown.reduce((count, { value }) => count + Number(!draft.has(value)), 0);

  useLayoutEffect(() => {
    const node = menu.current;
    if (!node) return;
    const place = () => {
      node.style.left = `${Math.max(4, Math.min(x, window.innerWidth - node.offsetWidth - 4))}px`;
      node.style.top = `${Math.max(4, Math.min(y, window.innerHeight - node.offsetHeight - 4))}px`;
    };
    place();
    const observer = new ResizeObserver(place);
    observer.observe(node);
    window.addEventListener('resize', place);
    return () => { observer.disconnect(); window.removeEventListener('resize', place); };
  }, [x, y]);

  useLayoutEffect(() => {
    const node = menu.current;
    const previous = document.activeElement;
    search.current?.focus({ preventScroll: true });
    return () => {
      if (previous instanceof HTMLElement && node?.contains(document.activeElement)) previous.focus({ preventScroll: true });
    };
  }, []);

  useLayoutEffect(() => {
    if (all.current) all.current.indeterminate = checked > 0 && checked < shown.length;
  }, [checked, shown.length]);

  useEffect(() => {
    const outside = (e: MouseEvent) => {
      if (e.target instanceof Node && !menu.current?.contains(e.target)) onClose();
    };
    const escape = (e: KeyboardEvent) => {
      if (e.key !== 'Escape' || e.isComposing) return;
      e.preventDefault();
      e.stopPropagation();
      onClose();
    };
    document.addEventListener('mousedown', outside, true);
    document.addEventListener('keydown', escape, true);
    return () => {
      document.removeEventListener('mousedown', outside, true);
      document.removeEventListener('keydown', escape, true);
    };
  }, [onClose]);

  const toggle = (values: Bucket[], show: boolean) => setDraft((current) => {
    const next = new Set(current);
    for (const { value } of values) {
      if (show) next.delete(value); else next.add(value);
    }
    return next;
  });
  const apply = (values: string[]) => { if (canApply) { onApply(values); onClose(); } };
  const sort = (descending: boolean) => { onSort(descending); onClose(); };

  return createPortal(
    <form ref={menu} className="menu sh-filter" role="dialog" aria-label={s.filter}
      onMouseDown={(e) => e.stopPropagation()} onKeyDown={(e) => {
        e.stopPropagation();
        if (e.key === 'Enter' && !e.nativeEvent.isComposing && !(e.target instanceof HTMLButtonElement)) {
          e.preventDefault();
          apply([...draft]);
        }
      }}
      onSubmit={(e) => { e.preventDefault(); e.stopPropagation(); apply([...draft]); }}>
      {canSort && <div className="sh-filter-sort">
        <button type="button" onClick={() => sort(false)}>{s.sortAsc}</button>
        <button type="button" onClick={() => sort(true)}>{s.sortDesc}</button>
      </div>}
      <input ref={search} className="sh-filter-search" type="search" placeholder={s.filterSearch} aria-label={s.filterSearch}
        value={query} onChange={(e) => { setQuery(e.target.value); if (list.current) list.current.scrollTop = 0; }} />
      <label className="sh-filter-item sh-filter-all">
        <input ref={all} type="checkbox" checked={shown.length > 0 && checked === shown.length} disabled={!canApply || !shown.length}
          onChange={(e) => toggle(shown, e.target.checked)} />
        <span>{s.filterAll}</span>
      </label>
      <div ref={list} className="sh-filter-list">
        {shown.map((bucket) => <label className="sh-filter-item" key={bucket.value}>
          <input type="checkbox" disabled={!canApply} checked={!draft.has(bucket.value)} onChange={(e) => toggle([bucket], e.target.checked)} />
          <span className="sh-filter-value" title={bucket.value || s.filterBlank}>{bucket.value || s.filterBlank}</span>
          <span className="sh-filter-count">{bucket.count.toLocaleString()}</span>
        </label>)}
      </div>
      {matches.length > LIMIT && <div className="sh-filter-limit">
        <span>{s.filterSearch}</span><span>{shown.length.toLocaleString()} / {matches.length.toLocaleString()}</span>
      </div>}
      <div className="sh-filter-foot">
        <button type="button" className="btn sm" disabled={!canApply} onClick={() => apply([])}>{s.filterClear}</button>
        <button type="submit" className="btn sm primary" disabled={!canApply}>{s.apply}</button>
      </div>
    </form>, document.body,
  );
}
