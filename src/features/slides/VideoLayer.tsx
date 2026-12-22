import { useEffect, useState, type SyntheticEvent } from 'react';
import { useT } from '../../shared/i18n';
import { IMuted, IPause, IPlay, IVolume } from '../../shared/ui/Icons';
import type { MediaCmd, MediaState, Rect, SlideMedia } from './media';

const TICK = 150;
const MIN_W = 220;

type Item = MediaState & { i: number; box: Rect };

const clock = (s: number) => `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, '0')}`;
const stop = (e: SyntheticEvent) => e.stopPropagation();

export default function VideoLayer({ media, scale, read, send }: {
  media: SlideMedia | null; scale: number; read?: () => MediaState[]; send?: (i: number, cmd: MediaCmd) => void;
}) {
  const t = useT().slides;
  const [items, setItems] = useState<Item[]>([]);

  useEffect(() => {
    if (!media?.count) { setItems([]); return; }
    const tick = () => {
      const now = read?.() ?? media.list();
      const next: Item[] = [];
      now.forEach((s, i) => { const box = media.box(i); if (box) next.push({ ...s, i, box }); });
      setItems((was) => (JSON.stringify(was) === JSON.stringify(next) ? was : next));
    };
    tick();
    const id = window.setInterval(tick, TICK);
    return () => window.clearInterval(id);
  }, [media, read]);

  const run = (i: number, cmd: MediaCmd) => (send ?? media?.send)?.(i, cmd);

  return (
    <>
      {items.map((x) => {
        const quiet = x.muted || x.volume === 0;
        return (
          <div key={x.i} className={`vid-box ${x.paused ? 'paused' : ''}`} style={{ left: x.box.x * scale, top: x.box.y * scale, width: x.box.w * scale, height: x.box.h * scale }}
            onClick={(e) => { if (x.ended) return; e.stopPropagation(); run(x.i, { toggle: true }); }}>
            <div className="vid-bar" style={{ minWidth: Math.min(MIN_W, x.box.w * scale) }} onClick={stop} onMouseDown={stop} onMouseUp={stop} onDoubleClick={stop} onContextMenu={(e) => { e.preventDefault(); stop(e); }}>
              <button onClick={() => run(x.i, { toggle: true })} title={x.paused ? t.videoPlay : t.videoPause} aria-label={x.paused ? t.videoPlay : t.videoPause}>{x.paused ? <IPlay size={15} /> : <IPause size={15} />}</button>
              <input className="vid-seek" type="range" min={0} max={x.d || 1} step={0.05} value={Math.min(x.t, x.d || 1)} disabled={!x.d} aria-label={t.videoSeek} title={t.videoSeek}
                onChange={(e) => run(x.i, { seek: Number(e.target.value) })} onPointerUp={(e) => e.currentTarget.blur()} />
              <span>{clock(x.t)} / {clock(x.d)}</span>
              <button onClick={() => run(x.i, { muted: !quiet })} title={quiet ? t.videoUnmute : t.videoMute} aria-label={quiet ? t.videoUnmute : t.videoMute}>{quiet ? <IMuted size={15} /> : <IVolume size={15} />}</button>
              <input className="vid-vol" type="range" min={0} max={1} step={0.02} value={quiet ? 0 : x.volume} aria-label={t.videoVolume} title={t.videoVolume}
                onChange={(e) => run(x.i, { volume: Number(e.target.value) })} onPointerUp={(e) => e.currentTarget.blur()} />
            </div>
          </div>
        );
      })}
    </>
  );
}
