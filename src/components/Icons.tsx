// Bộ biểu tượng nét mảnh 16px dùng chung.
import type { SVGProps } from 'react';

type P = SVGProps<SVGSVGElement> & { size?: number };
const base = ({ size = 16, ...p }: P) => ({ width: size, height: size, viewBox: '0 0 16 16', fill: 'none', stroke: 'currentColor', strokeWidth: 1.4, strokeLinecap: 'round' as const, strokeLinejoin: 'round' as const, ...p });

export const IHome = (p: P) => <svg {...base(p)}><path d="M2.5 7 8 2.5 13.5 7v6a.5.5 0 0 1-.5.5H10V10H6v3.5H3a.5.5 0 0 1-.5-.5Z" /></svg>;
export const IDoc = (p: P) => <svg {...base(p)}><path d="M4 1.8h5l3 3v9.4H4z" /><path d="M9 1.8v3h3M6 8h4M6 10.5h4" /></svg>;
export const ISlides = (p: P) => <svg {...base(p)}><rect x="2" y="3" width="12" height="8.5" rx="1" /><path d="M8 11.5V14M5.5 14h5" /></svg>;
export const ISheet = (p: P) => <svg {...base(p)}><rect x="2.5" y="2.5" width="11" height="11" rx="1" /><path d="M2.5 6.2h11M2.5 9.8h11M6.3 2.5v11" /></svg>;
export const IPlus = (p: P) => <svg {...base(p)}><path d="M8 3.5v9M3.5 8h9" /></svg>;
export const IChat = (p: P) => <svg {...base(p)}><path d="M3 3.5h10a1 1 0 0 1 1 1v6a1 1 0 0 1-1 1H7l-3 2.5v-2.5H3a1 1 0 0 1-1-1v-6a1 1 0 0 1 1-1Z" /></svg>;
export const ITruth = (p: P) => <svg {...base(p)}><path d="M8 1.8 13 4v4c0 3-2.2 5.2-5 6.2C5.2 13.2 3 11 3 8V4Z" /><path d="m5.8 8 1.6 1.6L10.4 6.5" /></svg>;
export const IImage = (p: P) => <svg {...base(p)}><rect x="2" y="2.5" width="12" height="11" rx="1.2" /><circle cx="5.8" cy="6.2" r="1.2" /><path d="m2.5 12 3.8-3.8 2.7 2.7 1.7-1.7L14 12.5" /></svg>;
export const ILink = (p: P) => <svg {...base(p)}><path d="M6.8 9.2a2.6 2.6 0 0 0 3.7 0l2.2-2.2a2.6 2.6 0 0 0-3.7-3.7l-.7.7M9.2 6.8a2.6 2.6 0 0 0-3.7 0L3.3 9a2.6 2.6 0 0 0 3.7 3.7l.7-.7" /></svg>;
export const IFolder = (p: P) => <svg {...base(p)}><path d="M2 4.2a1 1 0 0 1 1-1h3l1.5 1.6H13a1 1 0 0 1 1 1V12a1 1 0 0 1-1 1H3a1 1 0 0 1-1-1Z" /></svg>;
export const IFile = (p: P) => <svg {...base(p)}><path d="M4 1.8h5l3 3v9.4H4z" /><path d="M9 1.8v3h3" /></svg>;
export const IClip = (p: P) => <svg {...base(p)}><path d="m13 7.5-5.3 5.3a3.2 3.2 0 0 1-4.5-4.5l5.6-5.6a2.1 2.1 0 0 1 3 3L6.3 11.2a1 1 0 0 1-1.5-1.5L10 4.5" /></svg>;
export const IRegion = (p: P) => <svg {...base(p)}><path d="M2.5 5V3.5a1 1 0 0 1 1-1H5M11 2.5h1.5a1 1 0 0 1 1 1V5M13.5 11v1.5a1 1 0 0 1-1 1H11M5 13.5H3.5a1 1 0 0 1-1-1V11" /><path d="M6 6.5h4M6 9.5h2.5" /></svg>;
export const IMinus = (p: P) => <svg {...base(p)}><path d="M3.5 8h9" /></svg>;
export const IRefresh = (p: P) => <svg {...base(p)}><path d="M13 8a5 5 0 1 1-1.5-3.6M13 2.5V5h-2.5" /></svg>;
export const IExport = (p: P) => <svg {...base(p)}><path d="M8 2.5v7.5M5 7l3 3 3-3M3 12v1.5h10V12" /></svg>;
export const ISearch = (p: P) => <svg {...base(p)}><circle cx="7" cy="7" r="4.2" /><path d="m10.2 10.2 3.3 3.3" /></svg>;
export const IBack = (p: P) => <svg {...base(p)}><path d="M9.5 3.5 5 8l4.5 4.5" /></svg>;
export const IDots = (p: P) => <svg {...base(p)}><circle cx="4" cy="8" r=".9" fill="currentColor" /><circle cx="8" cy="8" r=".9" fill="currentColor" /><circle cx="12" cy="8" r=".9" fill="currentColor" /></svg>;
export const IPin = (p: P) => <svg {...base(p)}><path d="m9.5 2.5 4 4-2 1-2.5 2.5-.5 3-6-6 3-.5L8 4Z" /><path d="m2.5 13.5 3-3" /></svg>;
export const ITrash = (p: P) => <svg {...base(p)}><path d="M3 4.5h10M6.5 4.5V3h3v1.5M4.5 4.5l.6 8.5h5.8l.6-8.5" /></svg>;
export const IReveal = (p: P) => <svg {...base(p)}><path d="M6.5 3.5H3.5a1 1 0 0 0-1 1v8a1 1 0 0 0 1 1h8a1 1 0 0 0 1-1v-3M9.5 2.5h4v4M13.5 2.5 7.5 8.5" /></svg>;
export const ISpark = (p: P) => <svg {...base(p)}><path d="M8 1.5c.4 3.2 1.3 4.1 4.5 4.5-3.2.4-4.1 1.3-4.5 4.5-.4-3.2-1.3-4.1-4.5-4.5 3.2-.4 4.1-1.3 4.5-4.5Z" fill="currentColor" stroke="none" /><path d="M12.5 10.5c.2 1.4.6 1.8 2 2-1.4.2-1.8.6-2 2-.2-1.4-.6-1.8-2-2 1.4-.2 1.8-.6 2-2Z" fill="currentColor" stroke="none" /></svg>;
export const ICheck = (p: P) => <svg {...base(p)}><path d="m3.5 8.5 3 3 6-7" /></svg>;
export const IClose = (p: P) => <svg {...base(p)}><path d="m4 4 8 8M12 4l-8 8" /></svg>;
export const IEdit = (p: P) => <svg {...base(p)}><path d="M10.5 2.8 13.2 5.5 6 12.7l-3.2.5.5-3.2Z" /></svg>;
export const ICopy = (p: P) => <svg {...base(p)}><rect x="5" y="5" width="8.5" height="8.5" rx="1" /><path d="M11 5V3.5a1 1 0 0 0-1-1H3.5a1 1 0 0 0-1 1V10a1 1 0 0 0 1 1H5" /></svg>;
export const ISidebar = (p: P) => <svg {...base(p)}><rect x="2" y="2.5" width="12" height="11" rx="1.5" /><path d="M6 2.5v11" /></svg>;
