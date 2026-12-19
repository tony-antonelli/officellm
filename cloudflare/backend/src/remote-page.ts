export const REMOTE_HTML = `<!doctype html>
<html lang="vi">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1,viewport-fit=cover">
<meta name="theme-color" content="#131316">
<title>Điều khiển slide · OfficeLLM</title>
<style>
:root{color-scheme:dark;--bg:#131316;--card:#1d1d21;--line:#2d2d33;--ink:#f3f3f5;--mute:#a0a0aa;--ok:#5cc485;--warn:#e3a54f;--hl:#f2c94c}
*{box-sizing:border-box;-webkit-tap-highlight-color:transparent}
html,body{height:100%;margin:0}
body{background:var(--bg);color:var(--ink);font:16px/1.5 -apple-system,BlinkMacSystemFont,"Segoe UI",Roboto,Helvetica,Arial,sans-serif;overscroll-behavior:none;touch-action:manipulation}
main{height:100dvh;display:flex;flex-direction:column;gap:12px;max-width:720px;margin:0 auto;padding:calc(12px + env(safe-area-inset-top)) 14px calc(14px + env(safe-area-inset-bottom))}
header{display:flex;align-items:center;gap:8px;font-size:13px;color:var(--mute);min-height:24px}
header i{width:8px;height:8px;border-radius:50%;background:var(--warn);flex:none}
header.on i{background:var(--ok)}
header b{margin-left:auto;font-weight:600;font-size:15px;color:var(--ink);font-variant-numeric:tabular-nums}
#shot{position:relative;width:100%;aspect-ratio:16/9;max-height:42dvh;border-radius:10px;overflow:hidden;background:#000;flex:none;border:1px solid var(--line)}
#shot iframe{position:absolute;left:0;top:0;width:1920px;height:1080px;border:0;transform-origin:0 0;pointer-events:none;background:#fff}
#shot.black iframe{opacity:.25}
#black{position:absolute;inset:0;display:none;place-items:center;font-size:14px}
#shot.black #black{display:grid}
#notes{flex:1;min-height:0;overflow-y:auto;-webkit-overflow-scrolling:touch;background:var(--card);border:1px solid var(--line);border-radius:10px;padding:12px 14px}
#notes h2{margin:0 0 6px;font-size:12px;font-weight:600;color:var(--mute)}
#notes p{margin:0;font-size:18px;line-height:1.55;white-space:pre-wrap;overflow-wrap:anywhere}
#notes p.none{color:var(--mute);font-size:15px}
.ol-hl{border-radius:4px}
.ol-hl.on{background:var(--hl);color:#131316}
#notes .hint{display:none;margin:10px 0 6px;font-size:12px;font-weight:600;color:var(--mute)}
#notes .hint.on{display:block}
#marks{display:flex;flex-wrap:wrap;gap:8px}
#marks:empty{display:none}
#marks button{min-height:44px;padding:0 14px;border-radius:22px;font-size:15px;font-weight:600;background:var(--card);color:var(--ink);border:1px solid var(--line)}
#marks button.on{background:var(--hl);color:#131316;border-color:var(--hl)}
nav{display:grid;grid-template-columns:1fr 2fr;gap:10px;flex:none}
button{font:inherit;font-weight:600;border:1px solid var(--line);border-radius:12px;background:var(--card);color:var(--ink);min-height:72px;font-size:17px;touch-action:manipulation;user-select:none;-webkit-user-select:none}
button.go{background:#f3f3f5;color:#131316;border-color:#f3f3f5}
button:active{filter:brightness(.8)}
button:disabled{opacity:.35}
button:focus-visible{outline:2px solid var(--ok);outline-offset:2px}
#off{display:none;flex:1;place-content:center;text-align:center;gap:14px;padding:0 20px}
#off p{margin:0;font-size:17px}
#off button{min-height:48px;padding:0 22px;justify-self:center;display:none}
main.off #off{display:grid}
main.off #shot,main.off #notes,main.off nav,main.off header{display:none}
@media (orientation:landscape) and (max-height:520px){
main{max-width:none;display:grid;grid-template-columns:minmax(0,1.1fr) minmax(0,1fr);grid-template-rows:auto minmax(0,1fr) auto}
main.off{display:flex}
header{grid-column:1/-1}#shot{grid-row:2/4;max-height:none;align-self:start}
button{min-height:56px}
}
</style>
</head>
<body>
<main id="app" class="off">
<header id="bar" role="status"><i></i><span id="state"></span><b id="count"></b></header>
<div id="shot"><div id="black"></div></div>
<section id="notes"><h2 id="label"></h2><p id="text"></p><div id="hint" class="hint"></div><div id="marks"></div></section>
<nav><button id="prev"></button><button id="next" class="go"></button></nav>
<section id="off" role="status"><p id="why"></p><button id="again"></button></section>
</main>
<script nonce="__NONCE__">
(function () {
  var VI = { connecting: 'Đang kết nối…', on: 'Đã kết nối', lost: 'Mất kết nối, đang thử lại…', host: 'Đang chờ máy trình chiếu…', notes: 'Ghi chú', none: 'Slide này chưa có ghi chú.', prev: 'Trước', next: 'Tiếp', black: 'Màn hình đang tắt', step: 'bước', mark: 'Chạm để tô từ cần nói',
    bad: 'Mã không hợp lệ. Hãy quét lại mã QR trên màn hình trình chiếu.', ended: 'Buổi trình chiếu đã kết thúc.', taken: 'Điện thoại khác đang điều khiển. Trên máy trình chiếu, chọn “Dùng điện thoại khác” rồi quét mã mới.', replaced: 'Bộ điều khiển đang mở ở một thẻ khác.', again: 'Điều khiển tại đây' };
  var EN = { connecting: 'Connecting…', on: 'Connected', lost: 'Connection lost, retrying…', host: 'Waiting for the presenting computer…', notes: 'Notes', none: 'This slide has no notes.', prev: 'Back', next: 'Next', black: 'The screen is blacked out', step: 'step', mark: 'Tap to highlight words',
    bad: 'This code is not valid. Scan the QR code on the presenting screen again.', ended: 'The presentation has ended.', taken: 'Another phone is in control. On the presenting computer, choose “Use another phone” and scan the new code.', replaced: 'The remote is open in another tab.', again: 'Control from here' };
  var $ = function (id) { return document.getElementById(id); };
  var t = /^vi/i.test(navigator.language || '') ? VI : EN;
  var app = $('app'), bar = $('bar'), shot = $('shot'), notes = $('notes'), text = $('text'), hint = $('hint'), marksEl = $('marks');
  var css = '', state = null, shown = null, frame = null, ws = null, wait = 500, stopped = false, hostOn = false, timer = 0, heard = 0, lock = null, markList = [], active = [];

  function words() {
    document.documentElement.lang = t === VI ? 'vi' : 'en';
    $('label').textContent = t.notes; $('prev').textContent = t.prev; $('next').textContent = t.next; $('again').textContent = t.again; $('black').textContent = t.black;
  }
  function off(text, again) {
    app.className = 'off'; $('why').textContent = text; $('again').style.display = again ? 'block' : 'none';
  }
  function status(text, ok) {
    $('state').textContent = text; bar.className = ok ? 'on' : '';
    $('prev').disabled = $('next').disabled = !ok;
  }
  function fit() {
    if (!frame) return;
    var w = shot.clientWidth, h = shot.clientHeight, k = Math.min(w / 1920, h / 1080);
    frame.style.transform = 'translate(' + (w - 1920 * k) / 2 + 'px,' + (h - 1080 * k) / 2 + 'px) scale(' + k + ')';
  }
  function steps(f) {
    var d = f.contentDocument;
    if (!d || !state) return;
    Array.prototype.forEach.call(d.querySelectorAll('[data-ol-at]'), function (el) {
      el.classList.toggle('ol-wait', Number(el.getAttribute('data-ol-at')) >= state.step);
    });
  }
  function draw(msg) {
    shown = msg.at;
    var old = frame, f = document.createElement('iframe');
    f.setAttribute('sandbox', 'allow-same-origin');
    f.setAttribute('tabindex', '-1');
    f.title = 'Slide ' + (msg.at + 1);
    f.style.visibility = 'hidden';
    f.onload = function () {
      steps(f); f.style.visibility = '';
      if (old) old.remove();
    };
    f.srcdoc = '<!doctype html><html><head><meta charset="utf-8"><style>' + css + '</style></head><body class="ol-static">' + msg.html + '</body></html>';
    frame = f;
    Array.prototype.forEach.call(shot.querySelectorAll('iframe'), function (x) { if (x !== old) x.remove(); });
    shot.insertBefore(f, $('black'));
    fit();
  }
  function markIndex(phrase) {
    var i = markList.indexOf(phrase);
    if (i < 0) { i = markList.length; markList.push(phrase); }
    return i;
  }
  function paintMarks() {
    Array.prototype.forEach.call(text.querySelectorAll('.ol-hl'), function (s) {
      s.classList.toggle('on', active.indexOf(markList[Number(s.dataset.mark)]) >= 0);
    });
    Array.prototype.forEach.call(marksEl.querySelectorAll('button'), function (b) {
      var on = active.indexOf(markList[Number(b.dataset.mark)]) >= 0;
      b.classList.toggle('on', on); b.setAttribute('aria-pressed', on ? 'true' : 'false');
    });
  }
  function drawNotes() {
    text.textContent = ''; marksEl.textContent = ''; markList = [];
    hint.textContent = ''; hint.className = 'hint';
    var raw = state.notes || '';
    text.className = raw ? '' : 'none';
    if (!raw) { text.textContent = t.none; return; }
    var re = /==([^\n]+?)==/g, m, last = 0;
    while ((m = re.exec(raw))) {
      if (m.index > last) text.appendChild(document.createTextNode(raw.slice(last, m.index)));
      var phrase = m[1], s = document.createElement('span');
      s.className = 'ol-hl'; s.dataset.mark = String(markIndex(phrase)); s.textContent = phrase;
      text.appendChild(s);
      last = re.lastIndex;
    }
    if (last < raw.length) text.appendChild(document.createTextNode(raw.slice(last)));
    if (!markList.length) return;
    hint.textContent = t.mark; hint.className = 'hint on';
    Array.prototype.forEach.call(markList, function (phrase, i) {
      var b = document.createElement('button');
      b.type = 'button'; b.dataset.mark = String(i); b.textContent = phrase;
      marksEl.appendChild(b);
    });
    paintMarks();
  }
  function render() {
    if (!state) return;
    app.className = '';
    $('count').textContent = (state.at + 1) + ' / ' + state.total + (state.steps ? ' · ' + t.step + ' ' + state.step + '/' + state.steps : '');
    if (text.dataset.at !== String(state.at)) { notes.scrollTop = 0; text.dataset.at = String(state.at); active = []; }
    drawNotes();
    shot.className = state.black ? 'black' : '';
    if (frame && shown === state.at) steps(frame);
    fit();
  }
  function awake() {
    if (!navigator.wakeLock || document.visibilityState !== 'visible' || lock) return;
    navigator.wakeLock.request('screen').then(function (l) { lock = l; l.addEventListener('release', function () { lock = null; }); }).catch(function () {});
  }
  function phone() {
    var key = 'ol-remote', id = null;
    try { id = localStorage.getItem(key); } catch (e) {}
    if (!id) {
      id = Array.prototype.map.call(crypto.getRandomValues(new Uint8Array(16)), function (b) { return ('0' + b.toString(16)).slice(-2); }).join('');
      try { localStorage.setItem(key, id); } catch (e) {}
    }
    return id;
  }
  var me = phone();
  function connect() {
    clearTimeout(timer);
    var code = location.hash.slice(1).split('.');
    if (code.length !== 2 || !/^[A-Za-z0-9_-]{16,32}$/.test(code[0]) || !code[1]) { stopped = true; return off(t.bad); }
    var s = new WebSocket(location.origin.replace(/^http/, 'ws') + '/v1/remote/' + code[0]);
    ws = s;
    s.onopen = function () { heard = Date.now(); s.send(JSON.stringify({ type: 'hello', secret: code[1], phone: me })); };
    s.onmessage = function (e) {
      if (s !== ws) return;
      heard = Date.now();
      if (e.data === 'pong') return;
      var m; try { m = JSON.parse(e.data); } catch (x) { return; }
      if (m.type === 'ready' || m.type === 'host') {
        wait = 500; hostOn = m.type === 'ready' ? m.host : m.on;
        if (state) status(hostOn ? t.on : t.host, hostOn); else off(t.host);
        awake();
      } else if (m.type === 'theme') { css = m.css; }
      else if (m.type === 'slide') draw(m);
      else if (m.type === 'state') { t = m.lang === 'en' ? EN : VI; words(); state = m; hostOn = true; status(t.on, true); render(); }
    };
    s.onclose = function (e) {
      if (s !== ws || stopped) return;
      ws = null;
      var end = { 4001: t.bad, 4008: t.ended, 4009: t.taken, 4010: t.replaced }[e.code];
      if (end) { stopped = true; return off(end, e.code === 4010); }
      again();
    };
  }
  function again() {
    if (state) status(t.lost, false); else off(t.lost);
    clearTimeout(timer);
    timer = setTimeout(connect, wait);
    wait = Math.min(wait * 2, 8000);
  }
  function send(type) {
    if (!ws || ws.readyState !== 1 || !hostOn) return;
    ws.send(JSON.stringify({ type: type }));
    if (navigator.vibrate) navigator.vibrate(12);
  }
  marksEl.onclick = function (e) {
    var b = e.target;
    while (b && b !== marksEl && b.tagName !== 'BUTTON') b = b.parentNode;
    if (!b || b === marksEl) return;
    var phrase = markList[Number(b.dataset.mark)];
    if (phrase === undefined) return;
    var at = active.indexOf(phrase);
    if (at < 0) active.push(phrase); else active.splice(at, 1);
    paintMarks();
  };
  $('next').onclick = function () { send('next'); };
  $('prev').onclick = function () { send('prev'); };
  $('again').onclick = function () { stopped = false; wait = 500; off(t.connecting); connect(); };
  window.addEventListener('resize', fit);
  window.addEventListener('hashchange', function () { location.reload(); });
  window.addEventListener('online', function () { if (!ws && !stopped) connect(); });
  document.addEventListener('visibilitychange', function () {
    if (document.visibilityState !== 'visible') return;
    awake();
    if (stopped) return;
    if (!ws) { wait = 500; connect(); } else if (ws.readyState === 1) { ws.send('ping'); }
  });
  setInterval(function () {
    if (!ws || ws.readyState !== 1 || document.visibilityState !== 'visible') return;
    if (Date.now() - heard > 25000) { var dead = ws; ws = null; dead.close(); again(); return; }
    ws.send('ping');
  }, 8000);
  words(); off(t.connecting); connect();
})();
</script>
</body>
</html>`;
