import { useEffect, useRef, useState } from 'react';
import { convertFileSrc } from '@tauri-apps/api/core';
import { buildApi, filesApi, reelsApi } from '../../shared/api/client';
import { useT } from '../../shared/i18n';
import { IClose, IPlay } from '../../shared/ui/Icons';
import { MUSIC, SAMPLE, VOICES } from './voices';

type Audio = {
  music?: { style?: string };
  voice?: { speaker?: string; lines?: unknown[] };
  sfx?: unknown[];
  musicOff?: boolean;
  voiceOff?: boolean;
  sfxOff?: boolean;
};

export default function AudioMenu({ path, file, offline, onClose }: { path: string; file: string; offline: boolean; onClose: () => void }) {
  const r = useT().reels;
  const [doc, setDoc] = useState<{ audio?: Audio } | null>(null);
  const [error, setError] = useState('');
  const [playing, setPlaying] = useState('');
  const sound = useRef<HTMLAudioElement | null>(null);

  useEffect(() => {
    filesApi.readSource(path, file).then((s) => setDoc(JSON.parse(s))).catch((e) => setError(String(e)));
    return () => { sound.current?.pause(); };
  }, [path, file]);

  const save = async (fn: (a: Audio) => void) => {
    if (!doc) return;
    const next = JSON.parse(JSON.stringify(doc));
    next.audio = next.audio || {};
    fn(next.audio);
    setDoc(next);
    try {
      await filesApi.writeSource(path, file, JSON.stringify(next, null, 2) + '\n');
      buildApi.now(path);
    } catch (e) { setError(String(e)); }
  };

  const sample = async (id: string) => {
    sound.current?.pause();
    const v = VOICES.find((x) => x.id === id);
    setPlaying(id); setError('');
    try {
      const out = await reelsApi.voiceSample(id, SAMPLE[v?.lang ?? 'vi']);
      const a = new Audio(`${convertFileSrc(out)}?t=${Date.now()}`);
      sound.current = a;
      a.onended = () => setPlaying('');
      await a.play();
    } catch (e) { setError(String(e)); setPlaying(''); }
  };

  const a = doc?.audio ?? {};
  const music = a.musicOff ? 'none' : a.music?.style || 'none';
  const voice = a.voiceOff ? 'none' : a.voice?.speaker || 'auto';
  const lines = a.voice?.lines?.length ?? 0;
  const groups: [string, typeof VOICES][] = [
    [r.voiceVieneu, VOICES.filter((v) => v.engine === 'vieneu')],
    [r.voiceKokoro, VOICES.filter((v) => v.engine === 'kokoro')],
    [r.voiceEdge, VOICES.filter((v) => v.engine === 'edge')],
  ];

  return (
    <div className="reels-audio" role="dialog" aria-label={r.audio}>
      <header>
        <b>{r.audio}</b>
        <button className="icon-btn sm" onClick={onClose} title={r.close}><IClose size={12} /></button>
      </header>
      {!doc ? <div className="muted">{error || '…'}</div> : <>
        <label>{r.music}</label>
        <select value={music} onChange={(e) => save((x) => {
          if (e.target.value === 'none') { x.musicOff = true; return; }
          x.musicOff = false;
          x.music = { ...(x.music || {}), style: e.target.value };
        })}>
          <option value="none">{r.noMusic}</option>
          {MUSIC.map((m) => <option key={m.id} value={m.id}>{m.id} · {m.note}</option>)}
        </select>

        <label>{r.voice}</label>
        <div className="reels-audio-row">
          <select value={voice} onChange={(e) => save((x) => {
            if (e.target.value === 'none') { x.voiceOff = true; return; }
            x.voiceOff = false;
            x.voice = { ...(x.voice || { lines: [] }) };
            if (e.target.value === 'auto') delete x.voice.speaker; else x.voice.speaker = e.target.value;
          })}>
            <option value="none">{r.noVoice}</option>
            <option value="auto">{r.autoVoice}</option>
            {groups.map(([label, list]) => (
              <optgroup key={label} label={label}>
                {list.map((v) => <option key={v.id} value={v.id}>{v.name} · {v.note}</option>)}
              </optgroup>
            ))}
          </select>
          <button className="icon-btn" disabled={!!playing || voice === 'none' || voice === 'auto'} onClick={() => sample(voice)} title={r.listen}>
            {playing ? <span className="spinner sm" /> : <IPlay />}
          </button>
        </div>
        {voice !== 'none' && !lines && <div className="reels-audio-hint">{r.noLines}</div>}
        {!offline && VOICES.find((v) => v.id === voice && v.engine !== 'edge') && <div className="reels-audio-hint">{r.onlineFallback}</div>}

        <label className="reels-audio-check">
          <input type="checkbox" checked={!a.sfxOff} onChange={(e) => save((x) => { x.sfxOff = !e.target.checked; })} />
          {r.sfx} <span className="muted">({a.sfx?.length ?? 0})</span>
        </label>
        {error && <div className="reels-audio-hint err">{error}</div>}
      </>}
    </div>
  );
}
