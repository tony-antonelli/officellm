import assert from 'node:assert/strict';
import { test } from 'node:test';
import { arrange, hiddenFiles, playable, playIndex } from '../src/features/slides/hidden.ts';

const slide = (file: string, hidden = false, missing = false) => ({ file, hidden, missing });

test('presents only slides that exist and are not hidden', () => {
  assert.deepEqual(playable([slide('a'), slide('b', true), slide('c', false, true), slide('d')]).map((s) => s.file), ['a', 'd']);
});

test('starts at the selected slide, or the next one shown when it is hidden', () => {
  const deck = [slide('a', true), slide('b'), slide('c', true), slide('d'), slide('e', true)];
  assert.deepEqual(deck.map((_, i) => playIndex(deck, i)), [0, 0, 1, 1, 1]);
  assert.equal(playIndex([slide('a', true)], 0), 0);
  assert.equal(playIndex([], 0), 0);
});

test('keeps the hidden list in step with the deck', () => {
  const deck = { title: 'T', slides: ['a', 'b'], hidden: ['b'], extra: 1 };
  assert.deepEqual(arrange(deck, ['b', 'a'], hiddenFiles(deck.hidden)), { title: 'T', extra: 1, slides: ['b', 'a'], hidden: ['b'] });
  assert.deepEqual(arrange(deck, ['a'], hiddenFiles(deck.hidden)), { title: 'T', extra: 1, slides: ['a'] });
  assert.deepEqual(arrange(deck, ['a', 'b'], new Set()), { title: 'T', extra: 1, slides: ['a', 'b'] });
  assert.equal(hiddenFiles('b').size, 0);
});
