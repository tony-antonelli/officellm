const vi = {
  loading: 'Đang tải…',
  goneTitle: 'Liên kết không còn tồn tại',
  goneBody: 'Chủ dự án có thể đã tắt chia sẻ bằng link.',
  home: 'Về trang OfficeLLM',
  notBuilt: 'Dự án chưa có bản build nào được đồng bộ.',
  updated: (d: string) => `Cập nhật ${d}`,
  openApp: 'Mở trong OfficeLLM',
  getApp: 'Tải OfficeLLM',
  download: 'Tải PDF',
  openPdf: 'Mở PDF',
  present: 'Trình chiếu',
  slides: (n: number) => `${n} slide`,
  slide: (n: number) => `Slide ${n}`,
  exit: 'Thoát (Esc)',
  hint: '← → để chuyển slide',
};

const en: typeof vi = {
  loading: 'Loading…',
  goneTitle: 'This link no longer works',
  goneBody: 'The owner may have turned off link sharing.',
  home: 'Go to OfficeLLM',
  notBuilt: 'This project has no synced build yet.',
  updated: (d: string) => `Updated ${d}`,
  openApp: 'Open in OfficeLLM',
  getApp: 'Get OfficeLLM',
  download: 'Download PDF',
  openPdf: 'Open PDF',
  present: 'Present',
  slides: (n: number) => `${n} slide${n === 1 ? '' : 's'}`,
  slide: (n: number) => `Slide ${n}`,
  exit: 'Exit (Esc)',
  hint: '← → to change slides',
};

export const lang = typeof navigator !== 'undefined' && !navigator.language.toLowerCase().startsWith('vi') ? 'en' : 'vi';
export const t = lang === 'en' ? en : vi;
export const when = (ms: number) => new Intl.DateTimeFormat(lang === 'en' ? 'en' : 'vi-VN', { dateStyle: 'medium', timeStyle: 'short' }).format(ms);
