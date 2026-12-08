import { useEffect, useState } from 'react';
import { useT } from '../../shared/i18n';
import { ICloud, IPointer, IRegion } from '../../shared/ui/Icons';
import { RBook, REdit } from '../../shared/ui/RailIcons';
import './guide.css';

const KEY = 'officellm.guide.v1';

export const guideSeen = () => {
  try { return localStorage.getItem(KEY) === '1'; } catch { return true; }
};

function RegionArt() {
  return (
    <div className="gd-art">
      <div className="gd-bar"><span className="gd-seg"><i><IPointer size={13} /></i><i className="on"><IRegion size={13} /></i></span></div>
      <div className="gd-page">
        <b /><b className="w70" /><b className="w85" /><b className="w60" />
        <div className="gd-box" />
      </div>
      <div className="gd-chip"><IRegion size={12} /> <span /></div>
    </div>
  );
}

function ShareArt() {
  return (
    <div className="gd-art">
      <div className="gd-bar"><span className="gd-btn"><ICloud size={13} /> <em /></span></div>
      <div className="gd-people">
        <span className="gd-av a">A</span><span className="gd-av b">B</span><span className="gd-av c">C</span>
      </div>
      <div className="gd-invite"><span /><em /></div>
    </div>
  );
}

function LearnArt() {
  return (
    <div className="gd-art">
      <div className="gd-bar"><span className="gd-switch"><i><REdit size={12} /></i><i className="on"><RBook size={12} /></i></span></div>
      <div className="gd-qa">
        <div className="q" />
        <div className="a"><b /><b className="w70" /><span className="gd-cite" /></div>
      </div>
    </div>
  );
}

export default function Guide({ onClose }: { onClose: () => void }) {
  const t = useT();
  const g = t.guide;
  const slides = [
    { art: <RegionArt />, title: g.regionTitle, body: g.regionBody },
    { art: <ShareArt />, title: g.shareTitle, body: g.shareBody },
    { art: <LearnArt />, title: g.learnTitle, body: g.learnBody },
  ];
  const [i, setI] = useState(0);
  const last = i === slides.length - 1;
  const done = () => {
    try { localStorage.setItem(KEY, '1'); } catch { }
    onClose();
  };
  useEffect(() => {
    const k = (e: KeyboardEvent) => {
      if (e.key === 'Escape') done();
      else if (e.key === 'ArrowRight') setI((v) => Math.min(v + 1, slides.length - 1));
      else if (e.key === 'ArrowLeft') setI((v) => Math.max(v - 1, 0));
    };
    window.addEventListener('keydown', k);
    return () => window.removeEventListener('keydown', k);
  });
  const s = slides[i];
  return (
    <div className="modal-back">
      <div className="modal gd" role="dialog" aria-label={g.title}>
        <div className="gd-stage" key={i}>{s.art}</div>
        <div className="gd-step">{g.step(i + 1, slides.length)}</div>
        <div className="modal-title">{s.title}</div>
        <p className="gd-body">{s.body}</p>
        <div className="modal-foot">
          <div className="gd-dots">{slides.map((_, n) => <button key={n} className={n === i ? 'on' : ''} onClick={() => setI(n)} aria-label={g.step(n + 1, slides.length)} />)}</div>
          <span className="grow" />
          {!last && <button className="btn ghost sm" onClick={done}>{g.skip}</button>}
          {i > 0 && <button className="btn sm" onClick={() => setI(i - 1)}>{g.back}</button>}
          <button className="btn primary sm" onClick={() => (last ? done() : setI(i + 1))}>{last ? g.start : g.next}</button>
        </div>
      </div>
    </div>
  );
}
