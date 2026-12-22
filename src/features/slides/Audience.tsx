import { useCallback, useEffect, useRef, useState } from 'react';
import { fromMain, tellMain, type AudienceDeck, type AudienceView } from './audienceLink';
import { SLIDE_H, SLIDE_W, transitionOf } from './deck';
import { playable } from './hidden';
import { slideMedia, type SlideMedia } from './media';
import type { Stage } from './motion';
import SlideFrame from './SlideFrame';
import { useWheelStep } from './useWheelStep';

const TICK = 200;

export default function Audience() {
  const root = useRef<HTMLDivElement>(null);
  const [deck, setDeck] = useState<AudienceDeck | null>(null);
  const [view, setView] = useState<AudienceView>({ at: 0, step: 0, black: false });
  const [size, setSize] = useState({ w: window.innerWidth, h: window.innerHeight });
  const [transition, setTransition] = useState('fade');
  const stage = useRef<Stage | null>(null);
  const media = useRef<SlideMedia | null>(null);
  const now = useRef(view);
  now.current = view;
  const loaded = useRef(-1);

  const follow = useCallback(() => {
    const s = stage.current;
    if (!s || loaded.current !== now.current.at) return;
    const to = Math.min(now.current.step, s.count);
    while (s.at() < to && s.next());
    while (s.at() > to && s.prev());
    media.current?.sync();
    media.current?.hold(now.current.black);
  }, []);

  useEffect(() => {
    const subs = [
      fromMain('deck', setDeck),
      fromMain('view', setView),
      fromMain('media', (m) => { if (m.at === now.current.at) media.current?.send(m.i, m.cmd); }),
      fromMain('toggle', () => void media.current?.toggle()),
    ];
    void Promise.all(subs).then(() => tellMain('ready', null));
    const fit = () => setSize({ w: window.innerWidth, h: window.innerHeight });
    const key = (e: KeyboardEvent) => {
      if (e.metaKey || e.ctrlKey || e.altKey) return;
      e.preventDefault();
      tellMain('key', e.key);
    };
    const id = window.setInterval(() => { if (media.current?.count) tellMain('media', { at: loaded.current, list: media.current.list() }); }, TICK);
    window.addEventListener('resize', fit);
    window.addEventListener('keydown', key, true);
    return () => {
      subs.forEach((s) => void s.then((off) => off()));
      window.clearInterval(id);
      window.removeEventListener('resize', fit);
      window.removeEventListener('keydown', key, true);
    };
  }, []);

  useEffect(follow, [view, follow]);

  const onStage = useCallback((s: Stage | null) => {
    stage.current = s;
    if (!s) return;
    const to = now.current.step;
    s.open(to > 0 && to >= s.count);
  }, []);
  const onDoc = useCallback((at: number, d: Document | null) => {
    if (!d) { if (loaded.current === at) { media.current?.stop(); media.current = null; stage.current = null; loaded.current = -1; } return; }
    media.current?.stop();
    media.current = slideMedia(d, () => tellMain('fail', null));
    loaded.current = at;
    setTransition(transitionOf(d));
    follow();
  }, [follow]);

  useWheelStep(root, (d) => tellMain('step', d));

  const slide = deck ? playable(deck.data.slides)[view.at] : undefined;
  return (
    <div className="presenter audience" ref={root} onClick={() => tellMain('step', 1)} onContextMenu={(e) => { e.preventDefault(); tellMain('step', -1); }}>
      {deck && slide && (
        <div className={`presenter-stage tr-${transition}`} key={view.at}>
          <SlideFrame slide={slide} theme={deck.data.theme} dir={deck.dir} assets={deck.data.assets} width={Math.min(size.w, size.h * (SLIDE_W / SLIDE_H))} mode="present"
            onDoc={(d) => onDoc(view.at, d)} onStage={onStage} />
        </div>
      )}
      {view.black && <div className="presenter-black" />}
    </div>
  );
}
