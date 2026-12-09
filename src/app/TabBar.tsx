import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { IBack, IClose, IDoc, IForward, IHome, IPlus } from '../shared/ui/Icons';
import { useT } from '../shared/i18n';
import AccountMenu from '../features/account/AccountMenu';
import NotificationBell from '../features/notify/NotificationBell';
import PluginMenus from '../features/plugins/PluginMenus';
import { IS_WINDOWS, WinCaption, WinMenu } from './TitleBar';
import type { Tab } from './useTabs';
import { SINGLE_TAB } from '../shared/platform';

export type TabInfo = { title: string; busy: 'run' | 'wait' | '' };

type Drag = { id: string; pointer: number; startX: number; grab: number; x: number; active: boolean };

const THRESHOLD = 4;

export default function TabBar(props: {
  tabs: Tab[];
  active: string;
  info: (t: Tab) => TabInfo;
  onSelect: (id: string) => void;
  onClose: (id: string) => void;
  onAdd: () => void;
  onMove: (from: string, to: string) => void;
  nav: { canBack: boolean; canForward: boolean; back: () => void; forward: () => void };
}) {
  const strip = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const box = strip.current;
    if (!box) return;
    const wheel = (e: WheelEvent) => {
      if (box.scrollWidth <= box.clientWidth) return;
      const d = Math.abs(e.deltaX) > Math.abs(e.deltaY) ? e.deltaX : e.deltaY;
      if (!d) return;
      e.preventDefault();
      box.scrollLeft += d;
    };
    box.addEventListener('wheel', wheel, { passive: false });
    return () => box.removeEventListener('wheel', wheel);
  }, []);
  useEffect(() => {
    els.current.get(props.active)?.scrollIntoView({ block: 'nearest', inline: 'nearest' });
  }, [props.active, props.tabs.length]);
  const els = useRef(new Map<string, HTMLDivElement>());
  const drag = useRef<Drag | null>(null);
  const [dragging, setDragging] = useState<string | null>(null);
  const t = useT();
  const propsRef = useRef(props);
  propsRef.current = props;

  const place = () => {
    const d = drag.current;
    const el = d && els.current.get(d.id);
    if (!d || !el || !d.active) return;
    el.style.transform = `translateX(${d.x - el.offsetLeft}px)`;
  };

  const lefts = useRef(new Map<string, number>());

  useLayoutEffect(() => {
    place();
    const moving = drag.current?.active ? drag.current.id : null;
    els.current.forEach((el, id) => {
      const before = lefts.current.get(id);
      const now = el.offsetLeft;
      lefts.current.set(id, now);
      if (id === moving || before === undefined || before === now) return;
      el.style.transition = 'none';
      el.style.transform = `translateX(${before - now}px)`;
      void el.offsetWidth;
      el.style.transition = 'transform .16s cubic-bezier(.2, .8, .2, 1)';
      el.style.transform = '';
      el.addEventListener('transitionend', () => { el.style.transition = ''; }, { once: true });
    });
  }, [props.tabs]);

  const neighbourSwap = (d: Drag) => {
    const { tabs, onMove } = propsRef.current;
    const at = tabs.findIndex((t) => t.id === d.id);
    const el = els.current.get(d.id);
    if (at < 0 || !el) return;
    const centre = d.x + el.offsetWidth / 2;
    const mid = (i: number) => { const n = els.current.get(tabs[i].id); return n ? n.offsetLeft + n.offsetWidth / 2 : 0; };
    let to = at;
    while (to + 1 < tabs.length && centre > mid(to + 1)) to += 1;
    while (to - 1 >= 0 && to <= at && centre < mid(to - 1)) to -= 1;
    if (to !== at) onMove(d.id, tabs[to].id);
  };

  const onPointerDown = (e: React.PointerEvent<HTMLDivElement>, id: string) => {
    if (e.button !== 0) return;
    props.onSelect(id);
    const el = els.current.get(id);
    const box = strip.current;
    if (!el || !box) return;
    const originX = box.getBoundingClientRect().left - box.scrollLeft;
    drag.current = { id, pointer: e.pointerId, startX: e.clientX, grab: e.clientX - originX - el.offsetLeft, x: el.offsetLeft, active: false };

    const move = (ev: PointerEvent) => {
      const d = drag.current;
      if (!d || ev.pointerId !== d.pointer) return;
      if (!d.active) {
        if (Math.abs(ev.clientX - d.startX) < THRESHOLD) return;
        d.active = true;
        setDragging(d.id);
        document.body.classList.add('tab-dragging');
      }
      const max = box.scrollWidth - (els.current.get(d.id)?.offsetWidth || 0);
      d.x = Math.max(0, Math.min(max, ev.clientX - originX - d.grab));
      place();
      neighbourSwap(d);
    };
    const up = () => {
      const d = drag.current;
      drag.current = null;
      window.removeEventListener('pointermove', move);
      window.removeEventListener('pointerup', up);
      window.removeEventListener('pointercancel', up);
      document.body.classList.remove('tab-dragging');
      const node = d && els.current.get(d.id);
      if (node && d?.active) {
        node.style.transition = 'transform .16s cubic-bezier(.2, .8, .2, 1)';
        node.style.transform = '';
        node.addEventListener('transitionend', () => { node.style.transition = ''; }, { once: true });
      }
      setDragging(null);
    };
    window.addEventListener('pointermove', move);
    window.addEventListener('pointerup', up);
    window.addEventListener('pointercancel', up);
  };

  const nav = (
    <div className="frame-nav">
      <button className="frame-nav-btn" title={t.tabs.back} aria-label={t.tabs.back} disabled={!props.nav.canBack} onClick={props.nav.back}><IBack size={15} /></button>
      <button className="frame-nav-btn" title={t.tabs.forward} aria-label={t.tabs.forward} disabled={!props.nav.canForward} onClick={props.nav.forward}><IForward size={15} /></button>
    </div>
  );
  const current = props.tabs.find((x) => x.id === props.active);

  const row = (
    <header className={`frame-top ${IS_WINDOWS ? 'win' : ''}`} data-tauri-drag-region>
      {!IS_WINDOWS && nav}
      <div className="tabs" role="tablist" ref={strip}>
        {props.tabs.map((tab, i) => {
          const { title, busy } = props.info(tab);
          const on = tab.id === props.active;
          const prevOn = props.tabs[i - 1]?.id === props.active;
          return (
            <div
              key={tab.id}
              ref={(el) => { if (el) els.current.set(tab.id, el); else els.current.delete(tab.id); }}
              role="tab"
              aria-selected={on}
              title={tab.project || t.tabs.home}
              className={`tab ${on ? 'on' : ''} ${i > 0 && !on && !prevOn ? 'sep' : ''} ${dragging === tab.id ? 'dragging' : ''}`}
              onPointerDown={(e) => onPointerDown(e, tab.id)}
              onAuxClick={(e) => { if (e.button === 1) { e.preventDefault(); props.onClose(tab.id); } }}
            >
              <span className="tab-ic">{tab.project ? <IDoc size={14} /> : <IHome size={14} />}</span>
              <span className="tab-title">{title}</span>
              {busy && <span className={`tab-busy ${busy}`} title={busy === 'wait' ? t.tabs.waiting : t.tabs.working} />}
              {!SINGLE_TAB && <button
                className="tab-x" title={t.tabs.close}
                onPointerDown={(e) => e.stopPropagation()}
                onClick={(e) => { e.stopPropagation(); props.onClose(tab.id); }}
              >
                <IClose size={10} />
              </button>}
            </div>
          );
        })}
        {!SINGLE_TAB && <button className="tab-add" title={t.tabs.add} onClick={props.onAdd}><IPlus size={14} /></button>}
      </div>
      <div className="frame-drag" data-tauri-drag-region />
      <PluginMenus project={current?.project || undefined} />
      <div className="frame-actions" id="frame-actions" />
      {!IS_WINDOWS && <NotificationBell />}
      {!IS_WINDOWS && <AccountMenu />}
    </header>
  );

  if (!IS_WINDOWS) return row;
  return (
    <>
      <div className="win-title" data-tauri-drag-region>
        <WinMenu />
        {nav}
        <div className="win-title-name">
          <span className="win-title-ic">{current?.project ? <IDoc size={14} /> : <IHome size={14} />}</span>
          <span className="win-title-text">{current?.project ? props.info(current).title : 'OfficeLLM'}</span>
        </div>
        <div className="win-title-tools">
          <NotificationBell />
          <AccountMenu />
        </div>
        <WinCaption />
      </div>
      {row}
    </>
  );
}
