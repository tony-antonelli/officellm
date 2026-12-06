export type VoiceOption = { id: string; name: string; note: string; lang: 'vi' | 'en'; engine: 'vieneu' | 'kokoro' | 'edge' };

const vieneu: [string, string][] = [
  ['Hải Đăng', 'nam · Bắc · tự nhiên'], ['Thiện Minh', 'nam · Bắc · kể chuyện, trầm'], ['Xuân Vĩnh', 'nam · Bắc'],
  ['Quốc Tuấn', 'nam · Bắc'], ['Phạm Tuyên', 'nam · Bắc'], ['Adam bựa', 'nam · Bắc · lầy'],
  ['Minh Đức', 'nam · Bắc · tin tức'], ['Thanh Bình', 'nam · Bắc · kể chuyện'], ['Quang Sơn', 'nam · Trung'],
  ['Thái Sơn', 'nam · Nam · kể chuyện'], ['Đức Trí', 'nam · Nam · đọc truyện'],
  ['Trúc Ly', 'nữ · Bắc'], ['Ngọc Huyền', 'nữ · Bắc'], ['Đoan Trang', 'nữ · Bắc'],
  ['Mai Anh', 'nữ · Bắc · tin tức'], ['Ngọc Linh', 'nữ · Bắc · kể chuyện'], ['Quỳnh Anh', 'nữ · Bắc · đọc truyện'],
  ['Ngọc Trân', 'nữ · Trung'], ['Thùy Dung', 'nữ · Nam · tin tức'], ['Mỹ Duyên', 'nữ · Nam · đọc truyện'],
];

const kokoro: [string, string, string][] = [
  ['af_heart', 'Heart', 'nữ · US · ấm'], ['af_bella', 'Bella', 'nữ · US · sáng'],
  ['am_michael', 'Michael', 'nam · US · trầm'], ['am_fenrir', 'Fenrir', 'nam · US · khoẻ'],
  ['bf_emma', 'Emma', 'nữ · UK · nhẹ nhàng'], ['bm_george', 'George', 'nam · UK · kể chuyện'],
];

const edge: [string, string, string, 'vi' | 'en'][] = [
  ['edge:vi-VN-HoaiMyNeural', 'Hoài My', 'nữ · Bắc', 'vi'], ['edge:vi-VN-NamMinhNeural', 'Nam Minh', 'nam · Bắc', 'vi'],
  ['edge:en-US-AvaMultilingualNeural', 'Ava', 'nữ · US', 'en'], ['edge:en-US-AndrewNeural', 'Andrew', 'nam · US', 'en'],
  ['edge:en-GB-SoniaNeural', 'Sonia', 'nữ · UK', 'en'], ['edge:en-GB-RyanNeural', 'Ryan', 'nam · UK', 'en'],
];

export const VOICES: VoiceOption[] = [
  ...vieneu.map(([id, note]) => ({ id, name: id, note, lang: 'vi' as const, engine: 'vieneu' as const })),
  ...kokoro.map(([id, name, note]) => ({ id, name, note, lang: 'en' as const, engine: 'kokoro' as const })),
  ...edge.map(([id, name, note, lang]) => ({ id, name, note, lang, engine: 'edge' as const })),
];

export const MUSIC: { id: string; note: string }[] = [
  { id: 'chill', note: 'lofi ấm, chậm' }, { id: 'upbeat', note: 'pop sáng, vui tươi' },
  { id: 'tense', note: 'căng, nhịp tim' }, { id: 'playful', note: 'tung tăng, marimba' },
  { id: 'epic', note: 'điện ảnh, trống trận' }, { id: 'retro-8bit', note: 'game 8-bit' },
  { id: 'piano', note: 'piano nhẹ' }, { id: 'news', note: 'bản tin' },
];

export const SAMPLE = { vi: 'Xin chào, đây là giọng đọc thử cho video của bạn.', en: 'Hi there, this is a voice sample for your video.' };
