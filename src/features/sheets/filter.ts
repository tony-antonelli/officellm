import type { BuiltSheet } from './book';

export type Filter = Record<number, string[]>;
export type Bucket = { value: string; count: number };

export function distinct(sheet: BuiltSheet, col: number, headerRows: number): Bucket[] {
  const buckets = new Map<string, { bucket: Bucket; number?: number }>();
  for (let row = Math.max(0, headerRows); row < sheet.rows; row += 1) {
    const value = sheet.values[row]?.[col] ?? '';
    let entry = buckets.get(value);
    if (!entry) {
      entry = { bucket: { value, count: 0 } };
      buckets.set(value, entry);
    }
    entry.bucket.count += 1;
    if (entry.number === undefined && value.trim() && sheet.kinds[row]?.[col] === 'n') {
      const number = Number(value.replace(/,/g, ''));
      if (Number.isFinite(number)) entry.number = number;
    }
  }

  return [...buckets.values()].sort((left, right) => {
    if (left.bucket.value === right.bucket.value) return 0;
    if (!left.bucket.value) return 1;
    if (!right.bucket.value) return -1;
    if (left.number !== undefined) {
      if (right.number === undefined) return -1;
      if (left.number !== right.number) return left.number - right.number;
    } else if (right.number !== undefined) return 1;
    return left.bucket.value.localeCompare(right.bucket.value);
  }).map(({ bucket }) => bucket);
}

export function visibleRows(sheet: BuiltSheet, headerRows: number, filter: Filter): number[] | null {
  const hidden = Object.entries(filter).filter(([, values]) => values.length)
    .map(([col, values]) => ({ col: Number(col), values: new Set(values) }));
  if (!hidden.length) return null;

  const rows: number[] = [];
  for (let row = 0; row < sheet.rows; row += 1) {
    if (row < headerRows || hidden.every(({ col, values }) => !values.has(sheet.values[row]?.[col] ?? ''))) rows.push(row);
  }
  return rows;
}

export function isFiltered(filter: Filter): boolean {
  return Object.values(filter).some((values) => values.length > 0);
}
