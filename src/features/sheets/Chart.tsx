import type { JSX } from 'react';
import { useT } from '../../shared/i18n';
import './chart.css';

export type ChartSeries = { name: string; values: (number | null)[] };
export type ChartData = { source?: number; type: 'bar' | 'line' | 'pie'; title: string; anchor: [number, number]; width: number; height: number; labels: string[]; series: ChartSeries[] };

const HEADER_H = 32;
const TURN = 2 * Math.PI;
const color = (index: number) => `var(--chart-${index % 8 + 1})`;
const numeric = (value: number | null | undefined): value is number => typeof value === 'number' && Number.isFinite(value);
const tooltip = (label: string, series: string, value: number) => `${label} \u00b7 ${series}: ${value.toLocaleString(undefined, { maximumSignificantDigits: 21 })}`;

function niceTicks(min: number, max: number) {
  const extent = Math.max(-min, max);
  const unit = extent ? 10 ** Math.floor(Math.log10(extent)) || extent : 1;
  const low = min / unit;
  const high = max / unit;
  for (const step of [.1, .2, .25, .5, 1, 2, 2.5, 5, 10]) {
    let first = Math.floor(low / step);
    let last = Math.ceil(high / step);
    if (last - first > 4) continue;
    while (last - first < 3) {
      if (-low > high) first -= 1; else last += 1;
    }
    return { unit, ticks: Array.from({ length: last - first + 1 }, (_, index) => (first + index) * step) };
  }
  return { unit, ticks: [-20, -10, 0, 10, 20] };
}

function compact(value: number, percent: boolean) {
  const amount = percent ? value * 100 : value;
  const abs = Math.abs(amount);
  const round = (number: number) => Number(number.toPrecision(3));
  if (percent) return `${round(amount)}%`;
  if (abs >= 1e15 || (abs > 0 && abs < .001)) return amount.toExponential(1);
  if (abs >= 1e12) return `${round(amount / 1e12)}T`;
  if (abs >= 1e9) return `${round(amount / 1e9)}B`;
  if (abs >= 1e6) return `${round(amount / 1e6)}M`;
  if (abs >= 1e3) return `${round(amount / 1e3)}K`;
  return String(round(amount));
}

function arcPath(cx: number, cy: number, radius: number, start: number, angle: number) {
  const point = (at: number) => `${cx + radius * Math.cos(at)} ${cy + radius * Math.sin(at)}`;
  const edge = `A ${radius} ${radius} 0`;
  if (angle >= TURN - 1e-10) {
    return `M ${point(start)} ${edge} 0 1 ${point(start + Math.PI)} ${edge} 0 1 ${point(start)} Z`;
  }
  return `M ${cx} ${cy} L ${point(start)} ${edge} ${angle > Math.PI ? 1 : 0} 1 ${point(start + angle)} Z`;
}

function trimLabel(label: string, width: number) {
  const chars = Array.from(label);
  let used = 0;
  for (const [index, char] of chars.entries()) {
    used += /[^\x00-\u024f]/u.test(char) ? 12 : 7;
    if (used > width - (index + 1 < chars.length ? 7 : 0)) return `${chars.slice(0, index).join('')}\u2026`;
  }
  return label;
}

function cartesian(data: ChartData, width: number, height: number) {
  const { labels, series } = data;
  let min = 0;
  let max = 0;
  let any = false;
  let fractional = false;
  for (const { values } of series) {
    for (let index = 0; index < labels.length && index < values.length; index += 1) {
      const value = values[index];
      if (!numeric(value)) continue;
      any = true;
      min = Math.min(min, value);
      max = Math.max(max, value);
      fractional ||= !Number.isInteger(value);
    }
  }
  if (!any) return null;

  const axis = niceTicks(min, max);
  const percent = fractional && min >= -1 && max <= 1;
  const ticks = axis.ticks.map((tick) => {
    const value = tick * axis.unit;
    return compact(Number.isFinite(value) ? value : Math.sign(tick) * Number.MAX_VALUE, percent);
  });
  const left = 14 + Math.max(...ticks.map((label) => label.length)) * 7;
  const right = width - 12;
  const top = 10;
  const bottom = height - 24;
  const low = axis.ticks[0];
  const high = axis.ticks[axis.ticks.length - 1];
  const y = (tick: number) => bottom - (tick - low) / (high - low) * (bottom - top);
  const baseline = y(0);
  const group = (right - left) / labels.length;
  const x = (index: number) => left + (index + .5) * group;
  const stride = Math.max(1, Math.ceil(55 / group));
  const bar = group * .8 / series.length;

  return (
    <>
      {axis.ticks.map((tick, index) => (
        <g key={index}>
          <line className={tick === 0 ? 'sh-chart-zero' : 'sh-chart-grid'} x1={left} x2={right} y1={y(tick)} y2={y(tick)} />
          <text x={left - 6} y={y(tick)} textAnchor="end" dominantBaseline="central">{ticks[index]}</text>
        </g>
      ))}
      {labels.map((label, index) => {
        if (index % stride) return null;
        const center = x(index);
        const room = 2 * Math.min(center - 4, width - center - 4, group * stride / 2 - 4);
        return <text key={index} x={center} y={bottom + 16} textAnchor="middle">{trimLabel(label, room)}</text>;
      })}
      {series.map(({ name, values }, seriesIndex) => {
        const paint = color(seriesIndex);
        if (data.type === 'bar') {
          return <g key={seriesIndex} fill={paint}>{labels.map((label, index) => {
            const value = values[index];
            if (!numeric(value)) return null;
            const end = y(value / axis.unit);
            return (
              <rect key={index} x={x(index) - group * .4 + (seriesIndex + .08) * bar} y={value === 0 ? baseline - .5 : Math.min(end, baseline)}
                width={bar * .84} height={value === 0 ? 1 : Math.abs(end - baseline)}>
                <title>{tooltip(label, name, value)}</title>
              </rect>
            );
          })}</g>;
        }

        const segments: string[][] = [];
        let points: string[] = [];
        const markers = labels.map((label, index) => {
          const value = values[index];
          if (!numeric(value)) {
            if (points.length > 1) segments.push(points);
            points = [];
            return null;
          }
          const cx = x(index);
          const cy = y(value / axis.unit);
          points.push(`${cx},${cy}`);
          return <circle key={index} cx={cx} cy={cy} r={3} fill={paint}><title>{tooltip(label, name, value)}</title></circle>;
        });
        if (points.length > 1) segments.push(points);
        return (
          <g key={seriesIndex}>
            {segments.map((segment, index) => <polyline key={index} className="sh-chart-line" points={segment.join(' ')} stroke={paint} />)}
            {markers}
          </g>
        );
      })}
    </>
  );
}

function pieData(data: ChartData) {
  const values = data.series[0]?.values;
  return data.labels.flatMap((label, index) => {
    const value = values?.[index];
    return numeric(value) && value > 0 ? [{ label, value, index }] : [];
  });
}

function pie(data: ChartData, slices: ReturnType<typeof pieData>, width: number, height: number) {
  if (!slices.length) return null;
  const max = slices.reduce((largest, slice) => Math.max(largest, slice.value), 0);
  const total = slices.reduce((sum, slice) => sum + slice.value / max, 0);
  const cx = width / 2;
  const cy = height / 2;
  const radius = Math.min(cx, cy) - 8;
  let start = -Math.PI / 2;
  return slices.map(({ label, value, index }) => {
    const fraction = (value / max) / total;
    const angle = fraction * TURN;
    const mid = start + angle / 2;
    const path = arcPath(cx, cy, radius, start, angle);
    start += angle;
    return (
      <g key={index}>
        <path d={path} fill={color(index)}><title>{tooltip(label, data.series[0].name, value)}</title></path>
        {radius >= 26 && angle >= .35 && angle * radius * .64 >= 28 && (
          <text className="sh-chart-percent" x={cx + Math.cos(mid) * radius * .64} y={cy + Math.sin(mid) * radius * .64}
            textAnchor="middle" dominantBaseline="central">{Math.round(fraction * 100)}%</text>
        )}
      </g>
    );
  });
}

export default function Chart({ data, onRemove }: { data: ChartData; onRemove?: () => void }): JSX.Element {
  const t = useT().sheets;
  const slices = data.type === 'pie' ? pieData(data) : [];
  const legend = data.type === 'pie' ? slices : data.series.length > 1 ? data.series.map(({ name }, index) => ({ label: name, index })) : [];
  const legendHeight = legend.length ? Math.min(48, Math.max(0, (data.height - HEADER_H - 2) / 4)) : 0;
  const width = Math.max(120, data.width - 2);
  const height = Math.max(66, data.height - HEADER_H - legendHeight - 2);
  const plot = data.type === 'pie' ? pie(data, slices, width, height) : cartesian(data, width, height);

  return (
    <div className="sh-chart" style={{ width: data.width, height: data.height }}
      onMouseDown={(event) => { event.preventDefault(); event.stopPropagation(); }}
      onDoubleClick={(event) => event.stopPropagation()}
      onKeyDown={(event) => { if (event.key !== 'Tab') event.preventDefault(); event.stopPropagation(); }}>
      <div className="sh-chart-head">
        <span className="sh-chart-title" title={data.title}>{data.title}</span>
        {onRemove && <button className="sh-chart-remove" type="button" tabIndex={-1} title={t.chartRemove} aria-label={t.chartRemove}
          onClick={(event) => { event.stopPropagation(); onRemove(); }}>{'\u00d7'}</button>}
      </div>
      {plot ? <svg className="sh-chart-plot" viewBox={`0 0 ${width} ${height}`} role="img" aria-label={data.title} focusable="false">{plot}</svg>
        : <div className="sh-chart-empty">{t.chartEmpty}</div>}
      {legendHeight > 0 && (
        <div className="sh-chart-legend" style={{ height: legendHeight }} tabIndex={-1}>
          {legend.map(({ label, index }) => (
            <span className="sh-chart-item" key={index} title={label}>
              <span className="sh-chart-swatch" style={{ background: color(index) }} />
              <span className="sh-chart-label">{label}</span>
            </span>
          ))}
        </div>
      )}
    </div>
  );
}
