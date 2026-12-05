export const CONSOLE_HTML = `<!doctype html>
<html lang="vi">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<meta name="robots" content="noindex">
<title>OfficeLLM · Bản cập nhật giao diện</title>
<style>
:root{--bg:#f6f5f2;--card:#fff;--ink:#1d1c1a;--mute:#6f6b64;--line:#e6e2da;--accent:#c2410c;--ok:#15803d;--warn:#b45309;--bad:#b91c1c;font:14px/1.45 ui-sans-serif,system-ui,-apple-system,"Segoe UI",sans-serif}
*{box-sizing:border-box}body{margin:0;background:var(--bg);color:var(--ink)}
header{display:flex;align-items:center;gap:12px;padding:14px 24px;border-bottom:1px solid var(--line);background:var(--card);position:sticky;top:0;z-index:2}
header h1{font-size:15px;margin:0;font-weight:650}header .sp{flex:1}
main{max-width:1180px;margin:0 auto;padding:20px 24px 60px;display:grid;gap:16px}
.card{background:var(--card);border:1px solid var(--line);border-radius:10px;padding:16px}
.card h2{font-size:13px;text-transform:uppercase;letter-spacing:.04em;color:var(--mute);margin:0 0 12px;font-weight:600}
.row{display:flex;gap:8px;align-items:center;flex-wrap:wrap}
input,select,textarea{font:inherit;border:1px solid var(--line);border-radius:7px;padding:6px 9px;background:#fff;color:inherit}
input[type=checkbox]{padding:0}
button{font:inherit;border:1px solid var(--line);background:#fff;border-radius:7px;padding:6px 11px;cursor:pointer;color:inherit}
button:hover{border-color:#cfc9bd}button.primary{background:var(--ink);color:#fff;border-color:var(--ink)}
button.danger{color:var(--bad)}button:disabled{opacity:.45;cursor:default}
table{width:100%;border-collapse:collapse}th,td{text-align:left;padding:9px 8px;border-bottom:1px solid var(--line);vertical-align:top}
th{font-size:12px;color:var(--mute);font-weight:600}td.actions{white-space:nowrap;text-align:right}
td.actions button{padding:4px 8px;font-size:12.5px;margin-left:4px}
.tag{display:inline-block;font-size:11.5px;padding:1px 7px;border-radius:99px;border:1px solid var(--line);margin-right:4px;color:var(--mute)}
.tag.active{background:#ecfdf3;border-color:#bbf7d0;color:var(--ok);font-weight:600}.tag.off{background:#fef2f2;border-color:#fecaca;color:var(--bad)}
.tag.force{background:#fff7ed;border-color:#fed7aa;color:var(--warn)}
.mono{font-family:ui-monospace,SFMono-Regular,Menlo,monospace;font-size:12.5px}.mute{color:var(--mute)}
.status{display:flex;gap:18px;flex-wrap:wrap}.status b{display:block;font-size:18px}
#toast{position:fixed;bottom:18px;left:50%;transform:translateX(-50%);background:var(--ink);color:#fff;padding:8px 14px;border-radius:8px;opacity:0;transition:opacity .2s;pointer-events:none}
#toast.show{opacity:1}#toast.err{background:var(--bad)}
.grid{display:grid;grid-template-columns:repeat(auto-fit,minmax(180px,1fr));gap:10px}.grid label{display:grid;gap:4px;font-size:12.5px;color:var(--mute)}
.empty{padding:20px;text-align:center;color:var(--mute)}
</style>
</head>
<body>
<header>
  <h1>Bản cập nhật giao diện</h1>
  <span class="sp"></span>
  <label class="row mute">Kênh <select id="channel"></select></label>
  <input id="token" type="password" placeholder="Admin token" autocomplete="off" style="width:220px">
  <button id="save">Đăng nhập</button>
</header>
<main>
  <section class="card">
    <h2>Trạng thái kênh</h2>
    <div class="status">
      <div><span class="mute">Đang phát hành</span><b id="activeName">—</b></div>
      <div><span class="mute">Cập nhật lúc</span><b id="activeAt">—</b></div>
      <span class="sp" style="flex:1"></span>
      <div class="row">
        <button id="rollback">Quay về bản trước</button>
        <button id="builtin" class="danger">Dùng bản gốc trong app</button>
      </div>
    </div>
  </section>
  <section class="card">
    <h2>Tải bản mới lên</h2>
    <div class="grid">
      <label>Tệp zip (nội dung thư mục dist)<input id="file" type="file" accept=".zip,application/zip"></label>
      <label>Phiên bản<input id="version" placeholder="2026.12.05-1"></label>
      <label>Phiên bản app tương thích<input id="appVersion" value="*" placeholder="0.1.x"></label>
      <label>Ghi chú<input id="message" placeholder="Sửa lỗi…"></label>
    </div>
    <div class="row" style="margin-top:10px">
      <label class="row"><input id="force" type="checkbox"> Bắt buộc tải lại</label>
      <label class="row"><input id="activate" type="checkbox" checked> Phát hành ngay</label>
      <span style="flex:1"></span>
      <button id="upload" class="primary">Tải lên</button>
    </div>
  </section>
  <section class="card">
    <h2>Các bản</h2>
    <table>
      <thead><tr><th>Phiên bản</th><th>App</th><th>Ghi chú</th><th>Kích thước</th><th>Ngày tạo</th><th>Trạng thái</th><th></th></tr></thead>
      <tbody id="rows"></tbody>
    </table>
  </section>
  <section class="card">
    <h2>Lịch sử</h2>
    <table><tbody id="events"></tbody></table>
  </section>
</main>
<div id="toast"></div>
<script>
(function(){
  var $=function(id){return document.getElementById(id)};
  var state={channels:[],bundles:[],channel:sessionStorage.getItem('hu.channel')||'stable'};
  $('token').value=sessionStorage.getItem('hu.token')||'';
  function toast(msg,bad){var t=$('toast');t.textContent=msg;t.className=bad?'show err':'show';clearTimeout(t._h);t._h=setTimeout(function(){t.className=''},2600)}
  function api(path,opt){
    opt=opt||{};opt.headers=Object.assign({authorization:'Bearer '+$('token').value.trim()},opt.headers||{});
    return fetch('/admin/app'+path,opt).then(function(r){return r.json().catch(function(){return{}}).then(function(b){if(!r.ok)throw new Error(b.error||('HTTP '+r.status));return b})});
  }
  function el(tag,attrs,kids){var e=document.createElement(tag);for(var k in attrs||{}){if(k==='text')e.textContent=attrs[k];else if(k==='onclick')e.onclick=attrs[k];else e.setAttribute(k,attrs[k])}(kids||[]).forEach(function(c){if(c)e.appendChild(c)});return e}
  function size(n){return n>1048576?(n/1048576).toFixed(1)+' MB':Math.round(n/1024)+' KB'}
  function when(ms){return ms?new Date(ms).toLocaleString('vi-VN'):'—'}
  function active(){var c=state.channels.find(function(x){return x.channel===state.channel});return c||null}
  function run(p,ok){return p.then(function(){if(ok)toast(ok);return load()}).catch(function(e){toast(e.message,true)})}
  function render(){
    var chs=state.channels.map(function(c){return c.channel});
    state.bundles.forEach(function(b){if(chs.indexOf(b.channel)<0)chs.push(b.channel)});
    if(chs.indexOf(state.channel)<0)chs.push(state.channel);
    var sel=$('channel');sel.innerHTML='';chs.sort().forEach(function(c){sel.appendChild(el('option',{value:c,text:c}))});
    sel.appendChild(el('option',{value:'__new',text:'+ Kênh mới…'}));sel.value=state.channel;
    var a=active(),aid=a&&a.activeId,list=state.bundles.filter(function(b){return b.channel===state.channel});
    var cur=list.find(function(b){return b.id===aid});
    $('activeName').textContent=cur?cur.version:'Bản gốc trong app';$('activeAt').textContent=when(a&&a.updatedAt);
    $('rollback').disabled=!cur;$('builtin').disabled=!aid;
    var tb=$('rows');tb.innerHTML='';
    if(!list.length)tb.appendChild(el('tr',{},[el('td',{colspan:'7',class:'empty',text:'Chưa có bản nào trên kênh này.'})]));
    list.forEach(function(b){
      var tags=el('td');
      if(b.id===aid)tags.appendChild(el('span',{class:'tag active',text:'Đang phát hành'}));
      if(!b.enabled)tags.appendChild(el('span',{class:'tag off',text:'Đã tắt'}));
      if(b.force)tags.appendChild(el('span',{class:'tag force',text:'Bắt buộc'}));
      var acts=el('td',{class:'actions'},[
        el('button',{text:'Phát hành',onclick:function(){run(api('/channels/'+state.channel+'/active',{method:'POST',headers:{'content-type':'application/json'},body:JSON.stringify({id:b.id})}),'Đã phát hành '+b.version)}}),
        el('button',{text:b.enabled?'Tắt':'Bật',onclick:function(){run(patch(b,{enabled:!b.enabled}))}}),
        el('button',{text:b.force?'Bỏ bắt buộc':'Bắt buộc',onclick:function(){run(patch(b,{force:!b.force}))}}),
        el('button',{text:'Sửa',onclick:function(){var m=prompt('Ghi chú',b.message);if(m===null)return;var v=prompt('Phiên bản app tương thích',b.appVersion);if(v===null)return;run(patch(b,{message:m,appVersion:v}),'Đã lưu')}}),
        el('button',{class:'danger',text:'Xoá',onclick:function(){if(confirm('Xoá hẳn bản '+b.version+'? Không thể hoàn tác.'))run(api('/bundles/'+b.id,{method:'DELETE'}),'Đã xoá')}})
      ]);
      acts.firstChild.disabled=b.id===aid||!b.enabled;acts.lastChild.disabled=b.id===aid;acts.children[1].disabled=b.id===aid&&b.enabled;
      tb.appendChild(el('tr',{},[
        el('td',{},[el('b',{text:b.version}),el('div',{class:'mono mute',text:b.id.slice(0,8)})]),
        el('td',{class:'mono',text:b.appVersion}),el('td',{text:b.message||'—'}),
        el('td',{text:size(b.size)}),el('td',{text:when(b.createdAt)}),tags,acts]));
    });
  }
  function patch(b,body){return api('/bundles/'+b.id,{method:'PATCH',headers:{'content-type':'application/json'},body:JSON.stringify(body)})}
  var LABEL={publish:'Tải lên',activate:'Phát hành',rollback:'Quay về',builtin:'Dùng bản gốc',update:'Sửa',delete:'Xoá'};
  function load(){
    if(!$('token').value.trim())return Promise.resolve();
    return Promise.all([api('/bundles'),api('/events?channel='+encodeURIComponent(state.channel))]).then(function(r){
      state.channels=r[0].channels;state.bundles=r[0].bundles;render();
      var ev=$('events');ev.innerHTML='';
      if(!r[1].events.length)ev.appendChild(el('tr',{},[el('td',{class:'empty',text:'Chưa có thao tác nào.'})]));
      r[1].events.forEach(function(e){var b=state.bundles.find(function(x){return x.id===e.bundle_id});
        ev.appendChild(el('tr',{},[el('td',{class:'mute',text:when(e.at)}),el('td',{text:LABEL[e.action]||e.action}),el('td',{text:b?b.version:(e.bundle_id?e.bundle_id.slice(0,8):'bản gốc')}),el('td',{class:'mono mute',text:e.detail})]))});
    }).catch(function(e){toast(e.message,true)});
  }
  $('save').onclick=function(){sessionStorage.setItem('hu.token',$('token').value.trim());load()};
  $('channel').onchange=function(e){var v=e.target.value;if(v==='__new'){v=(prompt('Tên kênh (chữ thường, số, gạch ngang)')||'').trim();if(!/^[a-z][a-z0-9-]{0,31}$/.test(v)){render();return}}state.channel=v;sessionStorage.setItem('hu.channel',v);load()};
  $('rollback').onclick=function(){if(confirm('Quay về bản trước trên kênh '+state.channel+'?'))run(api('/channels/'+state.channel+'/rollback',{method:'POST'}),'Đã quay về bản trước')};
  $('builtin').onclick=function(){if(confirm('Mọi máy sẽ quay về giao diện gốc đi kèm app. Tiếp tục?'))run(api('/channels/'+state.channel+'/active',{method:'POST',headers:{'content-type':'application/json'},body:JSON.stringify({id:null})}),'Đã chuyển về bản gốc')};
  $('upload').onclick=function(){
    var f=$('file').files[0];if(!f||!$('version').value.trim())return toast('Chọn tệp zip và nhập phiên bản',true);
    var meta={channel:state.channel,version:$('version').value.trim(),appVersion:$('appVersion').value.trim()||'*',message:$('message').value.trim(),force:$('force').checked,activate:$('activate').checked};
    $('upload').disabled=true;
    run(api('/bundles',{method:'PUT',headers:{'content-type':'application/zip','x-bundle-meta':encodeURIComponent(JSON.stringify(meta))},body:f}),'Đã tải lên '+meta.version).then(function(){$('upload').disabled=false;$('file').value='';$('version').value=''});
  };
  load();
})();
</script>
</body>
</html>`;
