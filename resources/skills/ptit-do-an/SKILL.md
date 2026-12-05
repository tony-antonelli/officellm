---
name: ptit-do-an
description: Formatting rules, structure and assets for a PTIT graduation thesis (Appendix 1 of Decision 4228/QĐ-HV, 30/11/2026). Use when writing, outlining or laying out the thesis, making the cover, table of contents, lists, references or the defense summary slides, or checking the thesis before submission. Triggers - đồ án, báo cáo tốt nghiệp, quyển đồ án, bìa đồ án, khung đồ án, mẫu PTIT, QĐ 4228, slide bảo vệ, PTIT thesis, graduation thesis.
languages: [vi, en]
---

# PTIT graduation thesis (QĐ 4228/QĐ-HV)

This skill collects the presentation rules for the thesis, the chapter structure, assets (logo, cover borders, images of each official form) and a tool for extracting assets from PDFs. The thesis itself is written in Vietnamese: every Vietnamese string quoted below is text that must appear in the document exactly as written. Source files (if the user attached them as trusted sources):

| File | Content | Role |
| --- | --- | --- |
| `qd-4228-phu-luc.pdf` | Appendices 1 and 2 of QĐ 4228/QĐ-HV (scan, 15 pages) | **Binding rules** |
| `mau-1-nguyen-ngoc-long-B21DCCN078.pdf` | Sample thesis (Word, 153 pages) | Reference for real-world practice |
| `mau-2-datn.pdf` | Sample thesis (Google Docs, 144 pages) | Reference for real-world practice |

Both sample theses predate QĐ 4228, so they deviate from the rules in many places (no proper header/footer, the cover says "Khoa CNTT 1" instead of "Bộ Khoa học và Công nghệ", they include a supervisor comments page). When a sample and the rules differ, **follow the rules**. Learn from the samples only what the rules do not cover (how chapters are written, figure density, the task allocation table).

Detailed rules for each part: [references/quy-cach.md](references/quy-cach.md).

## Required order of the thesis

1. Outer cover (hard cover) + spine — Form 1 (Mẫu 1)
2. Fly leaf (left blank)
3. Inner cover — Form 2
4. Approval and assignment page (fully signed)
5. Group task allocation + group self-assessment — Form 3 (group theses)
6. Statement of originality ("Lời cam đoan") — Form 5
7. Acknowledgements ("Lời cảm ơn") — Form 6
8. Table of contents ("Mục lục") — Form 7
9. List of symbols and abbreviations ("Danh mục các ký hiệu và chữ viết tắt") — Form 8
10. List of tables ("Danh mục các bảng") — Form 9
11. List of figures ("Danh mục các hình vẽ") — Form 9
12. Introduction ("Mở đầu")
13. Chapter 1 … Chapter N
14. Conclusions and recommendations ("Kết luận, kiến nghị")
15. References ("Tài liệu tham khảo") — Form 11
16. Appendices ("Phụ lục", if any)

Page numbers are `i, ii, iii` from the Acknowledgements to the List of figures, and `1, 2, 3` from the Introduction to the end of the Appendices.

## Core rules (summary)

- A4 paper. Top/bottom margins 2.0 cm; left 3.0 cm; right 2.0 cm; header/footer 1.0 cm (see the contradiction below).
- Times New Roman 12 pt (or 13), justified, 3 pt before/after paragraphs, line spacing 1.1–1.2.
- Chapter titles: UPPER CASE, bold, 13–15 pt. Headings inside a chapter: bold, 13 pt. Font, size and style must be consistent for each heading level across the whole thesis.
- Heading numbers `1.1`, `1.1.1`, `1.1.1.a`. Equation numbers flush right.
- Figures: number and caption **below** the figure. Tables and figures are numbered `chapter.index` (e.g. "Bảng 2.3"), with notes, explanation and source under each table or figure.
- Header: left "Đồ án tốt nghiệp Đại học", right the chapter number and title. Footer: left the student name and class, right the page number.
- Abbreviations: spell out in brackets on first use, then list in the List of symbols and abbreviations, sorted A, B, C.
- No proverbs or idioms, no ornaments or decorative images at the top of pages, chapters or sections. No calligraphic fonts.
- References split into Vietnamese ("Tiếng Việt") / English ("Tiếng Anh") / Websites, sorted alphabetically by author.

## Contradictions in the rules — ask the supervisor or the faculty

| Point | Section II.5 (text) | Form 10 (content page) |
| --- | --- | --- |
| Margins | left 3.0; top/bottom/right 2.0 | left 2.0; right 3.0; top/bottom 2.0 |
| Header/footer | Header: "Đồ án tốt nghiệp Đại học" + chapter; Footer: student name, class + page number | Page number in the header; supervisor and student names in the footer, 10 pt |

Default in this skill: follow **section II.5** (the 3 cm left margin is the binding edge). Record the final decision in `references/quy-cach.md` once it has been confirmed.

Also note: Appendix 1 jumps from Form 3 to Form 5 (there is no Form 4 in the scan); the Statement of originality has a form (Form 5) but is not in the layout list of section I. Still place it before the Acknowledgements.

## Assets

| Path (inside the skill) | Description | Use |
| --- | --- | --- |
| `assets/logo/ptit-logo.png` | PTIT logo, 197×256 px, white background | Outer and inner cover. The samples place it ~101 pt wide (~3.6 cm) |
| `assets/khung/khung-bia-mau1.png` | Ornamental cover border, blue (1071×1600) | Optional; sample 1 places it at (59,76)–(560,760) pt |
| `assets/khung/khung-bia-mau2.png` | Ornamental cover border, black (1370×2048) | Optional; sample 2 places it at (50,32)–(551,716) pt |
| `assets/mau-qd4228/*.png` | Image of each official form in QĐ 4228 (Forms 1–3, 5–11) | Compare layouts when building pages |

The ornamental borders only appear in the sample theses, **not in Forms 1/2 of the decision** (the official forms use a plain rectangle). The logo is low resolution; for a printed hard cover, ask the faculty for the original logo file.

## Extracting from PDFs

`scripts/pdf_tool.py` (needs PyMuPDF, run with `uv run --with pymupdf python …`):

```bash
uv run --with pymupdf python .claude/skills/ptit-do-an/scripts/pdf_tool.py info <sample>.pdf
```

- `info`: fonts, sizes, estimated margins. A scanned PDF (such as QĐ 4228) reports no text layer.
- `skeleton`: first/last lines of each page, to rebuild the page order and table of contents.
- `images --page N --out DIR`: extract every image on a page (logo, borders) with its placement.
- `render --pages 4-13 --out DIR`: render pages to PNG so a scan can be read with Read.

## Workflow

1. Confirm the thesis details (title, supervisor, student ID, class, major) with the user. Never fill in student IDs, classes or dates yourself; leave a `[...]` placeholder and ask.
2. Build the front matter (cover → lists) in the order above, comparing against the images in `assets/mau-qd4228/`.
3. Write the Introduction and each chapter following the structure. Technical content comes from the trusted sources attached to the project (see AGENTS.md); figures come only from measured sources, never re-rounded or invented.
4. Style: once a chapter has content, run it through the `academic-prose` skill (academic Vietnamese, removing AI sentence patterns).
5. Check before submission with the checklist in `references/quy-cach.md` §Checklist.
6. Defense summary/slides: 8–16 pages or slides, presented in 10–12 minutes (the committee allows at most 20 minutes).

## Compiling the LaTeX thesis

- OfficeLLM compiles with Tectonic (`tectonic -X compile main.tex --outdir build`) on every save; the PDF goes to `build/main.pdf`.
- Overleaf: Menu → Compiler → **XeLaTeX**. Overleaf has no Times New Roman, so it falls back to TeX Gyre Termes (the same typeface design).
- Cover details, student name, class and supervisor are edited only in `cauhinh/thong-tin.tex`; formatting lives in `cauhinh/dinh-dang.tex`.
- Signed assignment page: save the scan as `trang-dau/nhiem-vu-da-ky.pdf` and it is inserted automatically.
- After compiling, `Underfull` warnings in the table of contents and references are harmless; `Overfull` warnings must be fixed.
