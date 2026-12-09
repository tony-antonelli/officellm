import { useLayoutEffect, useRef, useState, type JSX, type MouseEvent as RMouseEvent } from 'react';
import { createPortal } from 'react-dom';
import { useT } from '../../shared/i18n';
import { ICheck, IChevron } from '../../shared/ui/Icons';
import './format.css';

export type CellStyle = { bold?: boolean; italic?: boolean; color?: string; fill?: string; align?: 'left' | 'center' | 'right' };

type Menu = 'color' | 'fill' | 'format' | 'freeze' | 'chart';

const TEXT_COLORS = ['#111827', '#6b7280', '#f9fafb', '#c2414c', '#b45324', '#926514', '#20844f', '#107b7c', '#3676bb', '#754fac'];
const FILL_COLORS = ['#797979', '#b45960', '#a3633f', '#8d713a', '#6f7b40', '#4f845e', '#3e8080', '#527aa0', '#706fa9', '#93619b'];

const PATHS = {
  bold: 'M5 13V3h3.7a2.5 2.5 0 0 1 0 5H5m3.7 0h.5a2.5 2.5 0 0 1 0 5H5',
  italic: 'M7 3h5m-8 10h5m1-10L6 13',
  left: 'M2.5 3.5h11m-11 3h7m-7 3h11m-11 3h7',
  center: 'M2.5 3.5h11m-9 3h7m-9 3h11m-9 3h7',
  right: 'M2.5 3.5h11m-7 3h7m-11 3h11m-7 3h7',
  color: 'M4 10.5 8 2l4 8.5M5.3 8h5.4',
  fill: 'm3 6 4.5-4.5L12 6l-4.5 4.5a1 1 0 0 1-1.4 0L3 7.4A1 1 0 0 1 3 6Zm0 0h9m.7 2.5c.7 1 1.1 1.5 1.1 2.1a1.1 1.1 0 0 1-2.2 0c0-.6.4-1.1 1.1-2.1Z',
  merge: 'M2 3.5h12v9H2zM4 8h2.5m-1-1 1 1-1 1M12 8H9.5m1-1-1 1 1 1',
  unmerge: 'M2 3.5h12v9H2zM6.5 8H4m1-1L4 8l1 1m4.5-1H12m-1-1 1 1-1 1',
  freeze: 'M2.5 2.5h11v11h-11zM6 2.5v11m-3.5-7.5h11',
  chart: 'M2.5 2.5v11h11m-8-2.5V8m3 3V5m3 6V3.5',
};

function Icon({ name }: { name: keyof typeof PATHS }) {
  return <svg width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.4"
    strokeLinecap="round" strokeLinejoin="round" aria-hidden="true"><path d={PATHS[name]} /></svg>;
}

export default function FormatBar({ disabled, style, format, merged, canMerge, frozen, at, onStyle, onFormat, onMerge, onFreeze, onChart, onClose }: {
  disabled?: boolean;
  onClose: () => void;
  style: CellStyle;
  format: string;
  merged: boolean;
  canMerge: boolean;
  frozen: { rows: number; cols: number };
  at: { row: number; col: number };
  onStyle: (patch: CellStyle) => void;
  onFormat: (format: string) => void;
  onMerge: () => void;
  onFreeze: (rows: number, cols: number) => void;
  onChart: (type: 'bar' | 'line' | 'pie') => void;
}): JSX.Element {
  const s = useT().sheets;
  const [open, setOpen] = useState<{ kind: Menu; anchor: HTMLButtonElement; keyboard: boolean } | null>(null);
  const popover = useRef<HTMLDivElement>(null);
  const menu = disabled ? null : open?.kind;
  const currentFormat = format.toLowerCase() === 'general' ? '' : format;
  const formats = [[s.fmtGeneral, ''], [s.fmtNumber, '#,##0'], [s.fmtDecimal, '#,##0.00'], [s.fmtPercent, '0.0%'], [s.fmtDate, 'dd/mm/yyyy']];
  const formatLabel = formats.find(([, value]) => value === currentFormat)?.[0] ?? currentFormat;
  const aligns = [['left', s.alignLeft], ['center', s.alignCenter], ['right', s.alignRight]] as const;
  const charts = [['bar', s.chartBar], ['line', s.chartLine], ['pie', s.chartPie]] as const;
  const mergeLabel = merged ? s.unmerge : s.merge;

  useLayoutEffect(() => {
    const node = popover.current;
    if (disabled || !open || !node) return;
    const { anchor, keyboard } = open;
    const place = () => {
      const rect = anchor.getBoundingClientRect();
      const left = Math.max(4, Math.min(rect.left, window.innerWidth - node.offsetWidth - 4));
      const below = rect.bottom + 4;
      const above = rect.top - node.offsetHeight - 4;
      const top = below + node.offsetHeight > window.innerHeight - 4 && above >= 4 ? above : below;
      node.style.left = `${left}px`;
      node.style.top = `${Math.max(4, Math.min(top, window.innerHeight - node.offsetHeight - 4))}px`;
    };
    const outside = (e: MouseEvent) => {
      if (e.target instanceof Node && !node.contains(e.target) && !anchor.contains(e.target)) setOpen(null);
    };
    const escape = (e: KeyboardEvent) => {
      if (e.key !== 'Escape' || e.isComposing) return;
      e.preventDefault();
      e.stopPropagation();
      setOpen(null);
      onClose();
    };

    place();
    if (keyboard) node.querySelector('button')?.focus({ preventScroll: true });
    const observer = new ResizeObserver(place);
    observer.observe(node);
    window.addEventListener('resize', place);
    window.addEventListener('scroll', place, true);
    document.addEventListener('mousedown', outside, true);
    document.addEventListener('keydown', escape, true);
    return () => {
      observer.disconnect();
      window.removeEventListener('resize', place);
      window.removeEventListener('scroll', place, true);
      document.removeEventListener('mousedown', outside, true);
      document.removeEventListener('keydown', escape, true);
      if (keyboard && node.contains(document.activeElement)) onClose();
    };
  }, [disabled, open, onClose]);

  const toggle = (kind: Menu, e: RMouseEvent<HTMLButtonElement>) => {
    const anchor = e.currentTarget;
    const keyboard = e.detail === 0;
    if (open?.kind === kind) { setOpen(null); onClose(); }
    else setOpen({ kind, anchor, keyboard });
  };
  const choose = (action: () => void) => { setOpen(null); action(); };
  const option = (label: string, action: () => void, selected?: boolean) => (
    <button key={label} type="button" title={label} aria-pressed={selected} onMouseDown={(e) => e.preventDefault()} onClick={() => choose(action)}>
      {selected && <ICheck size={14} aria-hidden="true" />}{label}
    </button>
  );
  const palette = (kind: 'color' | 'fill', label: string, colors: string[]) => <>
    <div className="sh-palette">
      {colors.map((color) => <button key={color} type="button" className="sh-color" style={{ backgroundColor: color }}
        title={`${label}: ${color}`} aria-pressed={style[kind]?.toLowerCase() === color}
        onMouseDown={(e) => e.preventDefault()} onClick={() => choose(() => onStyle({ [kind]: color }))} />)}
    </div>
    {option(s.noColor, () => onStyle({ [kind]: '' }), !style[kind])}
  </>;
  const swatch = (kind: 'color' | 'fill', label: string) => (
    <button type="button" className="icon-btn sm sh-swatch" title={label} aria-expanded={menu === kind} disabled={disabled}
      onMouseDown={(e) => e.preventDefault()} onClick={(e) => toggle(kind, e)}>
      <Icon name={kind} /><span style={{ backgroundColor: style[kind] || undefined }} />
    </button>
  );

  return (
    <div className="sh-format">
      <div className="seg">
        <button type="button" title={s.bold} className={style.bold ? 'active' : undefined} aria-pressed={!!style.bold} disabled={disabled}
          onMouseDown={(e) => e.preventDefault()} onClick={() => onStyle({ bold: !style.bold })}><Icon name="bold" /></button>
        <button type="button" title={s.italic} className={style.italic ? 'active' : undefined} aria-pressed={!!style.italic} disabled={disabled}
          onMouseDown={(e) => e.preventDefault()} onClick={() => onStyle({ italic: !style.italic })}><Icon name="italic" /></button>
      </div>
      <div className="seg">
        {aligns.map(([align, label]) => {
          const pressed = (style.align ?? 'left') === align;
          return <button key={align} type="button" title={label} className={pressed ? 'active' : undefined} aria-pressed={pressed} disabled={disabled}
            onMouseDown={(e) => e.preventDefault()} onClick={() => onStyle({ align })}><Icon name={align} /></button>;
        })}
      </div>
      {swatch('color', s.textColor)}
      {swatch('fill', s.fillColor)}
      <span className="sh-format-divider" />
      <button type="button" className="icon-btn sm sh-format-drop" title={`${s.numberFormat}: ${formatLabel}`} aria-expanded={menu === 'format'} disabled={disabled}
        onMouseDown={(e) => e.preventDefault()} onClick={(e) => toggle('format', e)}>
        <span>{formatLabel}</span><IChevron size={12} aria-hidden="true" />
      </button>
      <button type="button" className={`icon-btn sm${merged ? ' active' : ''}`} title={mergeLabel} aria-pressed={merged} disabled={disabled || (!canMerge && !merged)}
        onMouseDown={(e) => e.preventDefault()} onClick={onMerge}><Icon name={merged ? 'unmerge' : 'merge'} /></button>
      <button type="button" className="icon-btn sm sh-format-drop" title={s.freeze} aria-expanded={menu === 'freeze'} disabled={disabled}
        onMouseDown={(e) => e.preventDefault()} onClick={(e) => toggle('freeze', e)}>
        <Icon name="freeze" /><IChevron size={12} aria-hidden="true" />
      </button>
      <button type="button" className="icon-btn sm sh-format-drop" title={s.chart} aria-expanded={menu === 'chart'} disabled={disabled}
        onMouseDown={(e) => e.preventDefault()} onClick={(e) => toggle('chart', e)}>
        <Icon name="chart" /><IChevron size={12} aria-hidden="true" />
      </button>
      {menu && createPortal(
        <div ref={popover} className="menu sh-format-menu" onMouseDown={(e) => e.stopPropagation()}>
          {menu === 'color' && palette('color', s.textColor, TEXT_COLORS)}
          {menu === 'fill' && palette('fill', s.fillColor, FILL_COLORS)}
          {menu === 'format' && formats.map(([label, value]) => option(label, () => onFormat(value), value === currentFormat))}
          {menu === 'freeze' && <>
            {option(s.freezeRows(at.row + 1), () => onFreeze(at.row + 1, frozen.cols))}
            {option(s.freezeCols(at.col + 1), () => onFreeze(frozen.rows, at.col + 1))}
            {(frozen.rows > 0 || frozen.cols > 0) && option(s.unfreeze, () => onFreeze(0, 0))}
          </>}
          {menu === 'chart' && charts.map(([type, label]) => option(label, () => onChart(type)))}
        </div>, document.body,
      )}
    </div>
  );
}
