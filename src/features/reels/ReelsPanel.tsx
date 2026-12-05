import { useCallback, useEffect, useRef, useState } from 'react';
import { convertFileSrc } from '@tauri-apps/api/core';
import { buildApi, reelsApi, type ReelsTools } from '../../shared/api/client';
import { onReelsExport, onReelsInstall, type ReelsProgress } from '../../shared/api/events';
import { useT } from '../../shared/i18n';
import type { BuildState, Manifest } from '../../shared/types';
import { IPlay, IRefresh } from '../../shared/ui/Icons';
import './reels.css';

type Info = { duration: number; width: number; height: number; fps: number; scenes: { start: number; duration: number; file: string }[] };
type Tab = 'preview' | 'video';

const fmt = (s: number) => `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, '0')}.${Math.floor((s % 1) * 10)}`;

export default function ReelsPanel({ path, m, build }: { path: string; m: Manifest; build: BuildState | null }) {
  const t = useT();
  const r = t.reels;
  const frame = useRef<HTMLIFrameElement>(null);
  const [html, setHtml] = useState('');
  const [info, setInfo] = useState<Info | null>(null);
  const [time, setTime] = useState(0);
  const [playing, setPlaying] = useState(false);
  const [tab, setTab] = useState<Tab>('preview');
  const [video, setVideo] = useState<string | null>(null);
  const [videoKey, setVideoKey] = useState(0);
  const [tools, setTools] = useState<ReelsTools | null>(null);
  const [progress, setProgress] = useState<ReelsProgress | null>(null);
  const [busy, setBusy] = useState<'' | 'export' | 'install'>('');
  const [note, setNote] = useState('');
  const timeRef = useRef(0);

  const load = useCallback(() => {
    reelsApi.bundle(path).then(setHtml).catch((e) => setNote(String(e)));
  }, [path]);

  useEffect(() => { load(); }, [load, build?.version, build?.finishedAt]);
  useEffect(() => {
    reelsApi.tools().then(setTools).catch(() => {});
    reelsApi.video(path).then(setVideo).catch(() => {});
  }, [path]);
  useEffect(() => {
    const a = onReelsExport((p) => { if (!p.path || p.path === path) setProgress(p); });
    const b = onReelsInstall(setProgress);
    return () => { a(); b(); };
  }, [path]);

  useEffect(() => {
    const onMsg = (e: MessageEvent) => {
      if (e.source !== frame.current?.contentWindow) return;
      const d = e.data || {};
      if (d.reel === 'info') {
        setInfo(d as Info);
        frame.current?.contentWindow?.postMessage({ reel: 'preview' }, '*');
        frame.current?.contentWindow?.postMessage({ reel: 'seek', t: Math.min(timeRef.current, Math.max(0, d.duration - 0.01)) }, '*');
      }
    };
    window.addEventListener('message', onMsg);
    return () => window.removeEventListener('message', onMsg);
  }, []);

  const seek = useCallback((v: number) => {
    timeRef.current = v;
    setTime(v);
    frame.current?.contentWindow?.postMessage({ reel: 'seek', t: v }, '*');
  }, []);

  useEffect(() => {
    if (!playing || !info) return;
    let raf = 0;
    let last = performance.now();
    const tick = (now: number) => {
      let next = timeRef.current + (now - last) / 1000;
      last = now;
      if (next >= info.duration) next = 0;
      seek(next);
      raf = requestAnimationFrame(tick);
    };
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  }, [playing, info, seek]);

  const install = async () => {
    setBusy('install'); setNote('');
    try { setTools(await reelsApi.install()); } catch (e) { setNote(String(e)); }
    setBusy(''); setProgress(null);
  };

  const exportMp4 = async () => {
    setBusy('export'); setNote(''); setPlaying(false);
    try {
      const out = await reelsApi.export(path);
      setVideo(out); setVideoKey((k) => k + 1); setTab('video'); setNote(r.exported);
    } catch (e) { setNote(String(e)); }
    setBusy(''); setProgress(null);
  };

  const ready = !!tools?.ffmpeg && !!tools?.chrome;
  const st = build?.status || 'idle';
  const status = busy === 'export' && progress
    ? (progress.stage === 'render' ? r.exporting(progress.done, progress.total) : progress.stage === 'encode' ? r.encoding : '')
    : busy === 'install' && progress?.total ? `${r.installing} ${Math.round((progress.done / progress.total) * 100)}%` : busy === 'install' ? r.installing : note;
  const ratio = info ? `${info.width} / ${info.height}` : '9 / 16';

  return (
    <section className="pdf-side reels-side">
      <header className="pdf-toolbar" data-tauri-drag-region>
        {(st === 'building' || st === 'error') && <span className={`pill ${st}`}><span className="pill-dot" />{t.slides.status[st] || st}</span>}
        <div className="seg">
          <button className={tab === 'preview' ? 'active' : ''} onClick={() => setTab('preview')}>{r.preview}</button>
          <button className={tab === 'video' ? 'active' : ''} onClick={() => { setTab('video'); setPlaying(false); }}>{r.video}</button>
        </div>
        <span className="muted ellipsis">{status}</span>
        <span className="spacer" data-tauri-drag-region />
        <button className="icon-btn" onClick={() => buildApi.now(path)} title={t.slides.rebuild}><IRefresh /></button>
        <button className="btn primary sm" disabled={!!busy || !ready} onClick={exportMp4}>{r.exportBtn}</button>
      </header>
      {tools && !ready && (
        <div className="reels-tools">
          <span>{r.needTools}</span>
          <button className="btn sm" disabled={!!busy || !tools.canInstall} onClick={install}>{busy === 'install' ? r.installing : r.install}</button>
        </div>
      )}
      <div className="reels-stage">
        {tab === 'preview' ? (
          <div className="reels-screen" style={{ aspectRatio: ratio }}>
            {html && <iframe ref={frame} title={m.name} sandbox="allow-scripts" srcDoc={html} />}
          </div>
        ) : video ? (
          <video key={videoKey} className="reels-screen" style={{ aspectRatio: ratio }} src={`${convertFileSrc(video)}?v=${videoKey}`} controls />
        ) : (
          <div className="reels-empty muted">{r.noVideo}</div>
        )}
      </div>
      {tab === 'preview' && (
        <footer className="reels-bar">
          <button className="icon-btn" onClick={() => setPlaying((p) => !p)} title={playing ? r.pause : r.play}>
            {playing ? <span className="reels-pause" /> : <IPlay />}
          </button>
          <input type="range" min={0} max={info?.duration || 1} step={0.01} value={time}
            onChange={(e) => { setPlaying(false); seek(Number(e.target.value)); }} />
          <span className="page-info">{fmt(time)} / {fmt(info?.duration || 0)}</span>
        </footer>
      )}
      {tab === 'preview' && info && (
        <div className="reels-scenes">
          {info.scenes.length === 0 ? <span className="muted">{r.noScenes}</span> : info.scenes.map((s, i) => (
            <button key={i} className={time >= s.start && time < s.start + s.duration ? 'on' : ''} onClick={() => { setPlaying(false); seek(s.start); }} title={s.file}>
              {r.scene(i + 1)} · {s.duration}s
            </button>
          ))}
        </div>
      )}
    </section>
  );
}
