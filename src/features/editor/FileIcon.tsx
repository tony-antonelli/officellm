type Kind = { label: string; color: string; size?: number };

const KINDS: Record<string, Kind> = {
  tex: { label: 'TeX', color: '#3d8b37', size: 6.2 },
  ltx: { label: 'TeX', color: '#3d8b37', size: 6.2 },
  bib: { label: 'BIB', color: '#c76b1f', size: 6.2 },
  sty: { label: 'STY', color: '#7b5bc4', size: 6.2 },
  cls: { label: 'CLS', color: '#7b5bc4', size: 6.2 },
  md: { label: 'M↓', color: '#3a7bd5', size: 7 },
  markdown: { label: 'M↓', color: '#3a7bd5', size: 7 },
  html: { label: '<>', color: '#e2632b', size: 8 },
  htm: { label: '<>', color: '#e2632b', size: 8 },
  css: { label: '#', color: '#2f74c0', size: 10 },
  json: { label: '{}', color: '#c9a227', size: 8.5 },
  js: { label: 'JS', color: '#c9a227', size: 7 },
  mjs: { label: 'JS', color: '#c9a227', size: 7 },
  ts: { label: 'TS', color: '#2f74c0', size: 7 },
  tsx: { label: 'TSX', color: '#2f74c0', size: 6 },
  py: { label: 'PY', color: '#3572a5', size: 7 },
  rs: { label: 'RS', color: '#b7410e', size: 7 },
  go: { label: 'GO', color: '#00add8', size: 7 },
  yaml: { label: 'YML', color: '#a74a8f', size: 6 },
  yml: { label: 'YML', color: '#a74a8f', size: 6 },
  puml: { label: 'UML', color: '#a74a8f', size: 6 },
  txt: { label: 'TXT', color: '#7a8594', size: 6 },
  csv: { label: 'CSV', color: '#3d8b37', size: 6 },
  pdf: { label: 'PDF', color: '#d93b30', size: 6 },
};

const IMAGES = new Set(['png', 'jpg', 'jpeg', 'gif', 'svg', 'webp', 'avif', 'bmp', 'eps']);

const extOf = (name: string) => {
  const i = name.lastIndexOf('.');
  return i > 0 ? name.slice(i + 1).toLowerCase() : '';
};

export function FileIcon({ name, size = 16 }: { name: string; size?: number }) {
  const ext = extOf(name);
  if (IMAGES.has(ext)) {
    return (
      <svg width={size} height={size} viewBox="0 0 16 16" aria-hidden>
        <rect x="1.5" y="2.5" width="13" height="11" rx="2" fill="#a074c4" />
        <circle cx="5.5" cy="6.2" r="1.4" fill="#fff" />
        <path d="M2.5 12.5 6.5 8.6l2.4 2.3 1.8-1.7 2.8 3.3Z" fill="#fff" opacity=".9" />
      </svg>
    );
  }
  const k = KINDS[ext];
  if (!k) {
    return (
      <svg width={size} height={size} viewBox="0 0 16 16" aria-hidden>
        <path d="M4 1.5h5.2L12.5 4.8v9.2a.5.5 0 0 1-.5.5H4a.5.5 0 0 1-.5-.5V2a.5.5 0 0 1 .5-.5Z" fill="none" stroke="#8a94a3" strokeWidth="1.1" />
        <path d="M9 1.7V5h3.3" fill="none" stroke="#8a94a3" strokeWidth="1.1" />
      </svg>
    );
  }
  return (
    <svg width={size} height={size} viewBox="0 0 16 16" aria-hidden>
      <rect x="0.5" y="2" width="15" height="12" rx="2.5" fill={k.color} />
      <text x="8" y="8.3" textAnchor="middle" dominantBaseline="central" fontSize={k.size ?? 7} fontWeight="700" fontFamily="ui-sans-serif, system-ui, sans-serif" fill="#fff">{k.label}</text>
    </svg>
  );
}

export function FolderIcon({ open, size = 16 }: { open: boolean; size?: number }) {
  return open ? (
    <svg width={size} height={size} viewBox="0 0 16 16" aria-hidden>
      <path d="M1.5 4a1 1 0 0 1 1-1h3.4l1.4 1.5h5.2a1 1 0 0 1 1 1V6H4.3a1 1 0 0 0-.95.7L1.5 12.3Z" fill="#c9a227" />
      <path d="M3.4 6.8a1 1 0 0 1 .95-.7h10.2a.6.6 0 0 1 .57.8l-1.8 5.4a1 1 0 0 1-.95.7H1.8Z" fill="#e8c25a" />
    </svg>
  ) : (
    <svg width={size} height={size} viewBox="0 0 16 16" aria-hidden>
      <path d="M1.5 4a1 1 0 0 1 1-1h3.4l1.4 1.5h6.2a1 1 0 0 1 1 1V12a1 1 0 0 1-1 1h-11a1 1 0 0 1-1-1Z" fill="#d9ae3c" />
      <path d="M1.5 6h13v6a1 1 0 0 1-1 1h-11a1 1 0 0 1-1-1Z" fill="#e8c25a" />
    </svg>
  );
}
