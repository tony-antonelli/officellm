import { IServer } from './Icons';

const files = import.meta.glob('../../assets/providers/*.svg', { query: '?raw', import: 'default', eager: true }) as Record<string, string>;
const SVG: Record<string, string> = Object.fromEntries(
  Object.entries(files).map(([path, svg]) => [path.split('/').pop()!.replace('.svg', ''), svg]),
);

export function ProviderIcon({ preset, size = 18 }: { preset: string; size?: number }) {
  const svg = SVG[preset];
  if (!svg) return <span className="prov-ic custom" style={{ width: size, height: size }}><IServer size={Math.round(size * 0.72)} /></span>;
  return <span className="prov-ic" style={{ width: size, height: size }} dangerouslySetInnerHTML={{ __html: svg }} />;
}
