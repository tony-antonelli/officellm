const vi = {
  loading: 'Đang tải…',
  signInTitle: 'Đăng nhập OfficeLLM',
  signInBody: 'Xem và cộng tác trên các dự án đã đồng bộ lên đám mây.',
  google: 'Tiếp tục với Google',
  github: 'Tiếp tục với GitHub',
  signInFailed: 'Đăng nhập không thành công. Thử lại nhé.',
  projects: 'Dự án',
  empty: 'Chưa có dự án nào trên đám mây. Bật đồng bộ trong app desktop để dự án hiện ở đây.',
  signOut: 'Đăng xuất',
  getApp: 'Tải app desktop',
  updated: (d: string) => `Cập nhật ${d}`,
  owner: (n: string) => `Chủ sở hữu: ${n}`,
  kinds: { docs: 'Tài liệu', slides: 'Slide', reels: 'Reels' } as Record<string, string>,
  roles: { owner: 'Chủ sở hữu', editor: 'Chỉnh sửa', commenter: 'Bình luận', viewer: 'Chỉ xem' } as Record<string, string>,
  error: 'Không tải được dữ liệu.',
  retry: 'Thử lại',
};

const en: typeof vi = {
  loading: 'Loading…',
  signInTitle: 'Sign in to OfficeLLM',
  signInBody: 'View and collaborate on your cloud-synced projects.',
  google: 'Continue with Google',
  github: 'Continue with GitHub',
  signInFailed: 'Sign-in failed. Please try again.',
  projects: 'Projects',
  empty: 'No cloud projects yet. Turn on sync in the desktop app to see them here.',
  signOut: 'Sign out',
  getApp: 'Get the desktop app',
  updated: (d: string) => `Updated ${d}`,
  owner: (n: string) => `Owner: ${n}`,
  kinds: { docs: 'Document', slides: 'Slides', reels: 'Reels' },
  roles: { owner: 'Owner', editor: 'Editor', commenter: 'Commenter', viewer: 'Viewer' },
  error: 'Could not load data.',
  retry: 'Retry',
};

export const lang = typeof navigator !== 'undefined' && !navigator.language.toLowerCase().startsWith('vi') ? 'en' : 'vi';
export const t = lang === 'en' ? en : vi;
export const when = (ms: number) => new Intl.DateTimeFormat(lang === 'en' ? 'en' : 'vi-VN', { dateStyle: 'medium', timeStyle: 'short' }).format(ms);
