import assert from 'node:assert/strict';
import { test } from 'node:test';
import { assetRefs, rememberOrigin, restoreOrigins, rewriteRefs } from '../src/features/slides/assets.ts';
import { hideNotes, writeNotes } from '../src/features/slides/notes.ts';

test('finds every local file a deck uses', () => {
  assert.deepEqual(
    assetRefs(['<img src="img/a.png"><img src="./img/b.jpg?x=1"><a href="https://x.vn/c.png"></a><a href="#s"></a><img src="data:image/png;base64,AA">', '.x{background:url("img/c.svg")}.y{src:url(f/d.woff2)}']),
    ['f/d.woff2', 'img/a.png', 'img/b.jpg', 'img/c.svg'],
  );
});

test('rewrites local references only', () => {
  assert.equal(rewriteRefs('<img src="img/a.png"><img src="https://x.vn/a.png">', (f) => `/p/${f}`), '<img src="/p/img/a.png"><img src="https://x.vn/a.png">');
});

test('edited slides go back to their file names', () => {
  rememberOrigin('blob:http://x/1', 'img/a.png');
  assert.equal(restoreOrigins('<img src="blob:http://x/1"><img src="blob:http://x/2">'), '<img src="img/a.png"><img src="blob:http://x/2">');
});

test('writes, replaces and removes speaker notes without touching the slide', () => {
  const slide = '<section class="slide">\n  <h1>A</h1>\n</section>\n';
  const one = writeNotes(slide, 'Chào $& <b>');
  assert.equal(one, '<section class="slide">\n  <h1>A</h1>\n  <aside class="notes">Chào $&amp; &lt;b&gt;</aside>\n</section>\n');
  const two = writeNotes(one, 'x\ny');
  assert.match(two, /<p>x<\/p>\n {4}<p>y<\/p>/);
  assert.equal(writeNotes(two, '  '), slide);
  assert.equal(writeNotes(slide, ''), slide);
  assert.equal(hideNotes(one), '<section class="slide">\n  <h1>A</h1>\n  <aside class="notes"></aside>\n</section>\n');
});
