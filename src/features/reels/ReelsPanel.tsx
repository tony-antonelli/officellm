import { useCallback, useEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { convertFileSrc } from '@tauri-apps/api/core';
import { save } from '@tauri-apps/plugin-dialog';
import { revealItemInDir } from '@tauri-apps/plugin-opener';
import { buildApi, filesApi, reelsApi, type ReelsTools, type VoiceTools } from '../../shared/api/client';
import { onReelsExport, onReelsInstall, type ReelsProgress } from '../../shared/api/events';
import { useT } from '../../shared/i18n';
import type { BuildState, Manifest } from '../../shared/types';
import { newLocalId } from '../../shared/format';
import { IChat, IClose, IInfo, IPlay, IRefresh, IReveal, ISave } from '../../shared/ui/Icons';
import type { ReelAttachment } from '../chat/attachments';
import VoiceNotice from './VoiceNotice';
import AudioMenu from './AudioMenu';
import StylePicker from './StylePicker';
import { queuePrompt } from '../../shared/pendingPrompt';
import { signalApp } from '../../shared/appActions';
import type { ReelStyle } from '../../shared/api/client';
import { useTabHold } from '../../shared/tabHold';
import './reels.css';

type Info = { duration: number; width: number; height: number; fps: number; scenes: { start: number; duration: number; file: string }[] };
type Tab = 'preview' | 'video';

const fmt = (s: number) => `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, '0')}.${Math.floor((s % 1) * 10)}`;

export default function ReelsPanel({ path, m, build, onAttach, onPlugins, statusSlot }: { path: string; m: Manifest; build: BuildState | null; onAttach: (a: ReelAttachment) => void; onPlugins: () => void; statusSlot?: HTMLElement | null }) {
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
  const [busy, setBusy] = useState<'' | 'export' | 'install' | 'voice' | 'audio'>('');
  const [voice, setVoice] = useState<VoiceTools | null>(null);
  const [note, setNote] = useState('');
  const [fail, setFail] = useState<{ title: string; detail: string } | null>(null);
  const [failOpen, setFailOpen] = useState(false);
  const report = useCallback((title: string, e: unknown) => { setFail({ title, detail: String(e) }); setNote(''); }, []);
  useTabHold(!!busy || playing);
  const timeRef = useRef(0);
  const ready = !!tools?.ffmpeg && !!tools?.chrome;
  const sound = useRef<HTMLAudioElement>(null);
  const [track, setTrack] = useState<string | null>(null);
  const [trackKey, setTrackKey] = useState(0);
  const [dragFrom, setDragFrom] = useState<number | null>(null);
  const [dragOver, setDragOver] = useState<number | null>(null);
  const [preparing, setPreparing] = useState(false);
  const [thumbs, setThumbs] = useState<{ t: number; file: string }[]>([]);
  const [audioOpen, setAudioOpen] = useState(false);
  const [stylesOpen, setStylesOpen] = useState(false);

  const load = useCallback(() => {
    reelsApi.bundle(path).then((h) => { setHtml(h); setFail(null); }).catch((e) => report(r.previewFailed, e));
  }, [path]);

  useEffect(() => { load(); }, [load, build?.version, build?.finishedAt]);
  useEffect(() => {
    reelsApi.tools().then(setTools).catch(() => {});
    reelsApi.voiceTools().then(setVoice).catch(() => {});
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
    const a = sound.current;
    if (a && Math.abs(a.currentTime - v) > 0.15) a.currentTime = v;
    frame.current?.contentWindow?.postMessage({ reel: 'seek', t: v }, '*');
  }, []);

  useEffect(() => {
    if (!playing || !info) return;
    let raf = 0;
    let last = performance.now();
    const a = sound.current;
    if (a && track) { a.currentTime = timeRef.current; a.play().catch(() => {}); }
    const tick = (now: number) => {
      let next = a && track && !a.paused ? a.currentTime : timeRef.current + (now - last) / 1000;
      last = now;
      if (next >= info.duration - 0.02) {
        next = 0;
        if (a && track) { a.currentTime = 0; a.play().catch(() => {}); }
      }
      timeRef.current = next;
      setTime(next);
      frame.current?.contentWindow?.postMessage({ reel: 'seek', t: next }, '*');
      raf = requestAnimationFrame(tick);
    };
    raf = requestAnimationFrame(tick);
    return () => { cancelAnimationFrame(raf); a?.pause(); };
  }, [playing, info, track]);

  useEffect(() => {
    const check = () => reelsApi.voiceTools().then((v) => setVoice((o) => (o && o.plugin === v.plugin && o.managed === v.managed ? o : v))).catch(() => {});
    const id = setInterval(check, 5000);
    window.addEventListener('focus', check);
    return () => { clearInterval(id); window.removeEventListener('focus', check); };
  }, []);

  useEffect(() => {
    if (!ready || build?.status === 'building') return;
    let live = true;
    let slow = false;
    const timer = setTimeout(() => { slow = true; if (live) setPreparing(true); }, 250);
    reelsApi.previewAudio(path)
      .then((out) => {
        if (!live) return;
        setTrack(out); setTrackKey((k) => k + 1);
        if (slow) setNote(r.audioReady);
      })
      .catch((e) => { if (live) report(r.audioFailed, e); })
      .finally(() => { clearTimeout(timer); if (live) setPreparing(false); });
    return () => { live = false; clearTimeout(timer); };
  }, [path, ready, build?.version, build?.finishedAt, build?.status, voice?.plugin, voice?.managed]);

  useEffect(() => {
    if (!tools?.chrome || build?.status === 'building') return;
    let live = true;
    const id = setTimeout(() => {
      reelsApi.thumbs(path).then((x) => { if (live) setThumbs(x); }).catch(() => {});
    }, 300);
    return () => { live = false; clearTimeout(id); };
  }, [path, tools?.chrome, build?.version, build?.finishedAt, build?.status]);

  const sceneAt = (v: number) => info?.scenes.findIndex((s) => v >= s.start && v < s.start + s.duration) ?? -1;

  const askAi = () => {
    if (!info) return;
    const i = Math.max(0, sceneAt(time));
    const s = info.scenes[i];
    if (!s) return;
    setPlaying(false);
    onAttach({ id: newLocalId(), type: 'reel', scene: i + 1, file: s.file, t: time, local: time - s.start, duration: s.duration, text: '' });
  };

  const pickStyle = async (s: ReelStyle) => {
    setStylesOpen(false);
    try {
      await reelsApi.applyStyle(path, s.id);
      const text = r.restylePrompt(s.id, s.name);
      queuePrompt(path, text);
      signalApp({ type: 'open', path, prompt: text });
    } catch (e) { report(r.taskFailed, e); }
  };

  const reorder = async (from: number, to: number) => {
    if (from === to) return;
    try {
      const file = m.main || 'reel.json';
      const before = await filesApi.readSource(path, file);
      const doc = JSON.parse(before);
      const list = doc.scenes as unknown[];
      const [it] = list.splice(from, 1);
      list.splice(to, 0, it);
      await filesApi.writeSource(path, file, JSON.stringify(doc, null, 2) + '\n', before);
      setNote(r.reordered);
      buildApi.now(path);
    } catch (e) { report(r.taskFailed, e); }
  };

  const install = async () => {
    setBusy('install'); setNote('');
    try { setTools(await reelsApi.install()); } catch (e) { report(r.taskFailed, e); }
    setBusy(''); setProgress(null);
  };

  const run = async (fn: (p: string) => Promise<string>) => {
    setBusy('export'); setNote(''); setPlaying(false);
    try {
      const out = await fn(path);
      setVideo(out); setVideoKey((k) => k + 1); setTab('video'); setNote(r.exported);
      reelsApi.previewAudio(path).then((a) => { setTrack(a); setTrackKey((k) => k + 1); }).catch(() => {});
    } catch (e) { report(r.taskFailed, e); }
    setBusy(''); setProgress(null);
  };

  const saveVideo = async () => {
    const dest = await save({ defaultPath: `${m.name || 'reel'}.mp4`, filters: [{ name: 'MP4', extensions: ['mp4'] }] });
    if (!dest) return;
    try { await reelsApi.saveVideo(path, dest); await revealItemInDir(dest); } catch (e) { report(r.taskFailed, e); }
  };

  const st = build?.status || 'idle';
  const status = busy === 'export' && progress
    ? (progress.stage === 'render' ? r.exporting(progress.done, progress.total) : progress.stage === 'encode' ? r.encoding : progress.stage === 'audio' ? r.mixing : '')
    : busy === 'voice' ? `${r.installingVoice} ${progress?.stage ?? ''}`
    : busy === 'install' && progress?.total ? `${r.installing} ${Math.round((progress.done / progress.total) * 100)}%` : busy === 'install' ? r.installing
    : preparing ? r.preparingAudio : note;
  const pct = busy === 'export' && progress?.stage === 'render' && progress.total ? Math.round((progress.done / progress.total) * 100)
    : busy === 'install' && progress?.total ? Math.round((progress.done / progress.total) * 100) : null;
  const working = !!busy || preparing;
  const statusItem = fail
    ? <button type="button" className="sb-item sb-btn err" title={r.showError} onClick={() => setFailOpen(true)}><IInfo size={12} />{fail.title}</button>
    : status ? <span className="sb-item sb-transfer" title={status}>
        {working && <span className={`sb-bar ${pct === null ? 'busy' : ''}`}><i style={pct === null ? undefined : { width: `${pct}%` }} /></span>}
        <span className="ellipsis">{status}</span>{pct !== null && <span className="sb-dim">{pct}%</span>}
      </span> : null;
  const ratio = info ? `${info.width} / ${info.height}` : '9 / 16';
  const total = info?.duration || 1;
  const current = sceneAt(time);
  const needVoice = voice && !voice.vieneu && !voice.kokoro;

  return (
    <section className="pdf-side reels-side">
      {needVoice && <VoiceNotice onInstall={onPlugins} />}
      {stylesOpen && <StylePicker onPick={pickStyle} onClose={() => setStylesOpen(false)} />}
      <header className="pdf-toolbar" data-tauri-drag-region>
        {(st === 'building' || st === 'error') && <span className={`pill ${st}`}><span className="pill-dot" />{t.slides.status[st] || st}</span>}
        <div className="seg">
          <button className={tab === 'preview' ? 'active' : ''} onClick={() => setTab('preview')}>{r.preview}</button>
          <button className={tab === 'video' ? 'active' : ''} onClick={() => { setTab('video'); setPlaying(false); }}>{r.video}</button>
        </div>
        <span className="spacer" data-tauri-drag-region />
        <button className="icon-btn" onClick={() => buildApi.now(path)} title={t.slides.rebuild}><IRefresh /></button>
        {video && <button className="icon-btn" disabled={!!busy} onClick={() => void revealItemInDir(video).catch(() => {})} title={r.reveal}><IReveal /></button>}
        {video && <button className="icon-btn" disabled={!!busy} onClick={() => void saveVideo()} title={r.saveAs}><ISave /></button>}
        {video && <button className="btn sm" disabled={!!busy || !ready} onClick={() => run(reelsApi.remix)} title={r.remixTip}>{r.remix}</button>}
        <button className="btn primary sm" disabled={!!busy || !ready} onClick={() => run(reelsApi.export)}>{r.exportBtn}</button>
      </header>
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
      {tab === 'preview' && info && (
        <div className="reels-timeline">
          {info.scenes.length === 0 ? <span className="muted">{r.noScenes}</span> : (
            <div className="reels-track">
              {info.scenes.map((s, i) => (
                <div key={`${s.file}:${i}`} draggable title={`${s.file} · ${r.dragTip}`}
                  className={`reels-clip${i === current ? ' on' : ''}${dragFrom === i ? ' dragging' : ''}${dragOver === i && dragFrom !== i ? ' over' : ''}`}
                  style={{ flexGrow: s.duration }}
                  onDragStart={(e) => { setDragFrom(i); e.dataTransfer.effectAllowed = 'move'; }}
                  onDragOver={(e) => { e.preventDefault(); setDragOver(i); }}
                  onDragLeave={() => setDragOver((o) => (o === i ? null : o))}
                  onDrop={(e) => { e.preventDefault(); if (dragFrom !== null) void reorder(dragFrom, i); setDragFrom(null); setDragOver(null); }}
                  onDragEnd={() => { setDragFrom(null); setDragOver(null); }}
                  onClick={(e) => {
                    const b = e.currentTarget.getBoundingClientRect();
                    setPlaying(false);
                    seek(Math.min(s.start + s.duration - 0.01, s.start + ((e.clientX - b.left) / b.width) * s.duration));
                  }}>
                  <div className="reels-film">
                    {thumbs.filter((x) => x.t >= s.start && x.t < s.start + s.duration).map((x) => (
                      <img key={x.file} src={convertFileSrc(x.file)} alt="" draggable={false} />
                    ))}
                  </div>
                  <span className="reels-clip-tag">{i + 1} · {s.duration}s</span>
                </div>
              ))}
              <div className="reels-head" style={{ left: `${(time / total) * 100}%` }} />
            </div>
          )}
        </div>
      )}
      <footer className="reels-bar">
        {track && <audio ref={sound} key={trackKey} src={`${convertFileSrc(track)}?v=${trackKey}`} preload="auto" />}
        {tab === 'preview' && <>
          <button className="icon-btn" onClick={() => setPlaying((p) => !p)} title={playing ? r.pause : r.play}>
            {playing ? <span className="reels-pause" /> : <IPlay />}
          </button>
          <input type="range" min={0} max={total} step={0.01} value={time}
            onChange={(e) => { setPlaying(false); seek(Number(e.target.value)); }} />
          <span className="page-info">{fmt(time)} / {fmt(info?.duration || 0)}</span>
          <button className="btn sm" disabled={!info?.scenes.length} onClick={askAi} title={r.askAiTip}><IChat /> {r.askAi}</button>
        </>}
        <button className="btn sm" onClick={() => setStylesOpen(true)}>✦ {r.styles}</button>
        <span className="reels-audio-wrap">
          <button className={`btn sm${audioOpen ? ' active' : ''}`} onClick={() => setAudioOpen((o) => !o)}>♪ {r.audio}</button>
          {audioOpen && <AudioMenu path={path} file={m.main || 'reel.json'} offline={!needVoice} onClose={() => setAudioOpen(false)} />}
        </span>
        {!statusSlot && statusItem}
        {tools && !ready && <button className="btn sm" disabled={!!busy || !tools.canInstall} onClick={install} title={r.needTools}>{r.install}</button>}
        {needVoice && <button className="btn sm ghost" onClick={onPlugins} title={r.offlineVoiceTip}>{r.offlineVoice}</button>}
      </footer>
      {statusSlot && statusItem && createPortal(statusItem, statusSlot)}
      {failOpen && fail && (
        <div className="reels-err-back" onMouseDown={(e) => { if (e.target === e.currentTarget) setFailOpen(false); }}>
          <div className="reels-err" role="dialog" aria-label={fail.title}>
            <header><b>{fail.title}</b><button className="icon-btn sm" onClick={() => setFailOpen(false)} title={r.close}><IClose size={12} /></button></header>
            <pre>{fail.detail}</pre>
            <footer>
              <button className="btn sm" onClick={() => void navigator.clipboard.writeText(fail.detail)}>{r.copyError}</button>
              <button className="btn sm" onClick={() => { setFail(null); setFailOpen(false); }}>{r.dismiss}</button>
            </footer>
          </div>
        </div>
      )}
    </section>
  );
}
