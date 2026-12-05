CREATE TABLE doc_types (
  id TEXT PRIMARY KEY,
  kind TEXT NOT NULL,
  label_vi TEXT NOT NULL,
  label_en TEXT NOT NULL,
  hint_vi TEXT NOT NULL DEFAULT '',
  hint_en TEXT NOT NULL DEFAULT '',
  position INTEGER NOT NULL DEFAULT 0
);

INSERT INTO doc_types (id, kind, label_vi, label_en, hint_vi, hint_en, position) VALUES
  ('thesis', 'docs', 'Đồ án, khoá luận', 'Thesis', 'Quyển đồ án, khoá luận tốt nghiệp', 'Graduation thesis or capstone', 10),
  ('report', 'docs', 'Báo cáo', 'Report', 'Báo cáo công việc, thực tập, dự án', 'Work, internship or project report', 20),
  ('paper', 'docs', 'Bài báo khoa học', 'Research paper', 'Bài báo hội nghị, tạp chí', 'Conference or journal paper', 30),
  ('essay', 'docs', 'Tiểu luận, bài tập', 'Essay, coursework', 'Tiểu luận, bài tập lớn môn học', 'Essays and course assignments', 40),
  ('defense', 'slides', 'Slide bảo vệ', 'Defense deck', 'Slide bảo vệ đồ án trước hội đồng', 'Slides for a thesis defense', 50),
  ('talk', 'slides', 'Thuyết trình', 'Presentation', 'Thuyết trình, seminar, báo cáo nhóm', 'Talks, seminars, team updates', 60);

CREATE TABLE market_templates (
  id TEXT PRIMARY KEY,
  title TEXT NOT NULL,
  summary TEXT NOT NULL,
  kind TEXT NOT NULL,
  doc_types TEXT NOT NULL DEFAULT '[]',
  main TEXT NOT NULL,
  version TEXT NOT NULL,
  author TEXT NOT NULL DEFAULT '',
  size INTEGER NOT NULL,
  files INTEGER NOT NULL,
  sha256 TEXT NOT NULL,
  object_key TEXT NOT NULL,
  position INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL
);

ALTER TABLE market_skills ADD COLUMN doc_types TEXT NOT NULL DEFAULT '[]';
