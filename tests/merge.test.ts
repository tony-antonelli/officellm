import assert from 'node:assert/strict';
import { test } from 'node:test';
import { mergeFile, mergeText } from '../src/shared/merge.ts';

const DOC = 'dong 1\ndong 2\ndong 3\ndong 4\ndong 5\n';
const deck = (slides: string[], extra: Record<string, unknown> = {}) => `${JSON.stringify({ title: 'T', slides, ...extra }, null, 2)}\n`;
const slidesOf = (text: string) => JSON.parse(text).slides;

test('edits in different places merge', () => {
  assert.deepEqual(mergeText('a\nb\nc\nd\ne\n', 'A\nb\nc\nd\ne\n', 'a\nb\nc\nd\nE\nf\n'), { text: 'A\nb\nc\nd\nE\nf\n', overlapped: false });
  assert.deepEqual(mergeText('a\nb', 'x\na\nb', 'a\nb\ny'), { text: 'x\na\nb\ny', overlapped: false });
  assert.deepEqual(mergeText('a\nb\n', 'a\nB\n', 'a\nB\n'), { text: 'a\nB\n', overlapped: false });
  assert.deepEqual(mergeText(DOC, DOC, DOC.replace('dong 2\n', '')), { text: DOC.replace('dong 2\n', ''), overlapped: false });
});

test('additions at the same place are both kept', () => {
  assert.deepEqual(mergeText('mo dau\n', 'mo dau\ndoan cua An\n', 'mo dau\ndoan cua Binh\n'), { text: 'mo dau\ndoan cua An\ndoan cua Binh\n', overlapped: false });
  assert.deepEqual(mergeText('a', 'a\nAn', 'a\nBinh'), { text: 'a\nAn\nBinh', overlapped: false });
});

test('edits in one long paragraph merge by word', () => {
  const base = '<p>Cau mot ve an toan. Cau hai ve chi phi. Cau ba ve ke hoach.</p>\n';
  assert.deepEqual(
    mergeText(base, base.replace('an toan', 'an toan lao dong'), base.replace('ke hoach', 'ke hoach quy 3')),
    { text: '<p>Cau mot ve an toan lao dong. Cau hai ve chi phi. Cau ba ve ke hoach quy 3.</p>\n', overlapped: false },
  );
  const clash = mergeText(base, base.replace('chi phi', 'ngan sách'), base.replace('chi phi', 'gia thanh'));
  assert.equal(clash.overlapped, true);
  assert.ok(clash.text.includes('ngan sách') && !clash.text.includes('gia thanh'));
  assert.equal(mergeText(DOC, DOC.replace('dong 3', 'dong 3 B'), DOC.replace('dong 3', 'dong 3 A')).text, DOC.replace('dong 3', 'dong 3 B A'));
});

test('a deck keeps slides added on both sides', () => {
  const base = deck(['s/1.html', 's/2.html', 's/3.html']);
  const merged = mergeFile('deck.json', base, deck(['s/1.html', 's/an.html', 's/2.html', 's/3.html']), deck(['s/1.html', 's/3.html', 's/binh.html'], { hidden: ['s/3.html'] }));
  assert.deepEqual(slidesOf(merged.text), ['s/1.html', 's/an.html', 's/3.html', 's/binh.html']);
  assert.deepEqual(JSON.parse(merged.text).hidden, ['s/3.html']);
  assert.equal(merged.overlapped, false);
  const appended = mergeFile('deck.json', base, deck(['s/1.html', 's/2.html', 's/3.html', 's/an.html']), deck(['s/1.html', 's/2.html', 's/3.html', 's/binh.html']));
  assert.equal(slidesOf(appended.text).length, 5);
  const moved = mergeFile('deck.json', deck(['a', 'b']), deck(['b', 'a']), deck(['a', 'b', 'c']));
  assert.deepEqual(slidesOf(moved.text), ['b', 'a', 'c']);
  const titles = mergeFile('deck.json', base, base.replace('"T"', '"An"'), base.replace('"T"', '"Binh"'));
  assert.ok(titles.overlapped && titles.text.includes('"An"'));
});

test('lists of objects merge by id', () => {
  const merged = mergeFile(
    'book.json',
    '{"sheets":[{"id":"a","name":"A"},{"id":"b","name":"B"}]}',
    '{"sheets":[{"id":"a","name":"A2"},{"id":"b","name":"B"},{"id":"c","name":"C"}]}',
    '{"sheets":[{"id":"b","name":"B","file":"b.csv"},{"id":"d","name":"D"}]}',
  );
  assert.deepEqual(JSON.parse(merged.text).sheets, [{ id: 'a', name: 'A2' }, { id: 'b', name: 'B', file: 'b.csv' }, { id: 'c', name: 'C' }, { id: 'd', name: 'D' }]);
  assert.equal(merged.overlapped, false);
});

test('large edits far apart still merge', () => {
  const rows = Array.from({ length: 3000 }, (_, i) => `dong ${i}\n`);
  const mine = [...rows];
  mine.splice(10, 3, 'An 1\n', 'An 2\n');
  const theirs = [...rows];
  theirs[2900] = 'Binh\n';
  theirs.push('cuoi\n');
  const merged = mergeText(rows.join(''), mine.join(''), theirs.join(''));
  const want = [...mine];
  want[2899] = 'Binh\n';
  want.push('cuoi\n');
  assert.equal(merged.text, want.join(''));
  assert.equal(merged.overlapped, false);
});
