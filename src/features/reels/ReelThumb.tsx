import { useEffect, useMemo, useRef } from 'react';
import RUNTIME from '../../../resources/reels/runtime.js?raw';
import type { TemplatePreview } from '../../shared/types';

const HEAD = "window.Reel={scene:function(f){var s=document.currentScript;(window.__reelQueue=window.__reelQueue||[]).push([s&&s.closest('.reel-scene'),f]);}};";
const LOOP = `window.__reelPreview=true;window.dispatchEvent(new Event('resize'));
var playing=false,t0=0;
function tick(now){if(!playing)return;window.__reel.draw(((now-t0)/1000)%window.__reel.duration);requestAnimationFrame(tick);}
window.__reel.ready.then(function(){window.__reel.draw(1.2);});
window.addEventListener('message',function(e){var m=e.data||{};if(m.reel==='play'&&!playing){playing=true;t0=performance.now();requestAnimationFrame(tick);}if(m.reel==='stop'){playing=false;window.__reel.draw(1.2);}});`;

const esc = (s: string) => s.replace(/<\/script/gi, '<\\/script');

export default function ReelThumb({ preview, title, playing }: { preview: TemplatePreview; title: string; playing: boolean }) {
  const frame = useRef<HTMLIFrameElement>(null);
  const doc = useMemo(() => {
    const scenes = preview.slides
      .map((html) => `<div class="reel-scene" data-duration="2.5">${html.split('{{TEN_DU_AN}}').join(title)}</div>`)
      .join('\n');
    return `<!doctype html><html><head><meta charset="utf-8"><style>html,body{margin:0;overflow:hidden;background:#000}.reel-stage{position:absolute;left:0;top:0;width:1080px;height:1920px;overflow:hidden;transform-origin:0 0}.reel-scene{position:absolute;inset:0;overflow:hidden}</style><style>${preview.theme}</style><script>window.__reelConfig={width:1080,height:1920,fps:30};${HEAD}</script></head><body><div class="reel-stage">${scenes}</div><script>${esc(RUNTIME)}</script><script>${LOOP}</script></body></html>`;
  }, [preview, title]);

  useEffect(() => {
    frame.current?.contentWindow?.postMessage({ reel: playing ? 'play' : 'stop' }, '*');
  }, [playing]);

  return (
    <div className="reel-thumb">
      <iframe ref={frame} title={title} sandbox="allow-scripts" srcDoc={doc} />
    </div>
  );
}
