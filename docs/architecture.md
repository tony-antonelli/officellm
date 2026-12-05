# Kiến trúc OfficeLLM

OfficeLLM là ứng dụng desktop (Tauri 2) để viết báo cáo cùng một LLM cài trên máy (Claude Code, Codex).
Lõi viết bằng Rust, giao diện bằng React + TypeScript.

## Lõi Rust (`src-tauri/src`)

Chia tầng theo clean architecture. Phụ thuộc chỉ hướng vào trong: tầng ngoài biết tầng trong, tầng trong
không biết tầng ngoài.

```
commands/        lệnh Tauri mỏng: đổi tham số, gọi service              (biết Tauri)
   │
application/     ca sử dụng: ProjectService, BuildService, ChatService  (chỉ biết domain + ports)
   │      ╲
domain/   ports.rs   mô hình, luật thuần │ trait cho thế giới bên ngoài
              ▲
infrastructure/  cài đặt cụ thể của ports: hệ tệp, Tectonic, CLI LLM, notify, sự kiện Tauri
```

| Thư mục | Nội dung |
|---|---|
| `domain/project.rs` | `Manifest`, `Truth`, `Resource`, `Conversation`; mọi sửa đổi đi qua `Manifest::apply(Change)` |
| `domain/chat.rs` | `ChatEvent` (sự kiện trực tiếp, trường `k`), `LogEntry` (lịch sử, trường `kind`), `FileRef` |
| `domain/build.rs` | `BuildState`, `BuildStatus`, `CompileOutput` |
| `domain/catalog.rs` | `Template`, `Recent`, `LlmInfo`, `FileStat`, `SourceFile` |
| `ports.rs` | `ProjectStore`, `RecentStore`, `TemplateCatalog`, `DocumentCompiler`, `FileWatcher`, `EventSink`, `LlmProvider`, `TurnSink`, `TurnHandle` |
| `application/projects.rs` | tạo, mở dự án; dịch `ProjectCommand` (từ giao diện, có IO) thành `Change` thuần |
| `application/builds.rs` | hàng đợi build mỗi dự án, gom thay đổi tệp (350 ms) thành một lần build |
| `application/chat.rs` | gửi lượt, khối bối cảnh lượt đầu, `TurnRecorder` gom stream thành lịch sử, quyền, dừng |
| `application/guide.rs` | sinh AGENTS.md và khối bối cảnh (hàm thuần) |
| `application/registry.rs` | `Compilers` (theo loại tài liệu), `Llms` (theo mã) |
| `infrastructure/fs_store.rs` | `officellm.json`, `.officellm/conversations/*.jsonl`, `.officellm/attachments/`, `resources/` |
| `infrastructure/tectonic.rs` | loại `docs`: LaTeX biên dịch bằng Tectonic |
| `infrastructure/llm/` | `claude.rs`, `codex.rs`: bộ phân tích thuần (dòng JSON vào, `Step` ra) + `process.rs` chạy tiến trình |
| `lib.rs` | composition root: hàm `compose` ráp cài đặt vào service |

Lỗi đi qua `error::AppError`, gửi sang giao diện thành một chuỗi.

## Giao diện (`src`)

```
app/        App: chọn Trang chủ hay Không gian dự án
features/   home · workspace · chat · pdf · library   (mỗi tính năng một thư mục)
shared/     api/client.ts (gọi lõi Rust), api/events.ts (sự kiện), types.ts, format.ts, llm.ts, ui/
styles/
```

- Chỉ `shared/api` gọi `invoke`/`listen`. Tên lệnh và kiểu khớp `src-tauri/src/commands` và `domain`.
- `features/workspace/Workspace.tsx` chỉ ráp; trạng thái nằm ở hook: `useProject`, `useChatSessions`,
  `useFileDrop`, `useSplit`.
- `features/chat/threadEvents.ts` vẽ `ChatEvent` lên `Thread`; không phân biệt LLM nào.
- `features/chat/attachments.ts` gói đoạn bôi đen, vùng khoanh, tệp thành lời nhắn (hàm thuần).

## Mở rộng

### Thêm một LLM (ví dụ Gemini CLI)

1. Tạo `src-tauri/src/infrastructure/llm/gemini.rs`, cài `LlmProvider`:
   - `info()` gọi `detect(...)`;
   - `start()` dựng tham số, `spawn`, gửi lời nhắn, rồi `proc.run(sink, reply, parser)`;
   - viết `Parser::line(&Value) -> Vec<Step>` đổi từng dòng JSON của CLI thành `ChatEvent`, kèm test.
2. Trong `infrastructure/llm/mod.rs`, thay `NotYetSupported { id: "gemini", … }` bằng provider mới.

Không phải sửa tầng ứng dụng hay giao diện: lịch sử, quyền, trạng thái chạy đều dựa trên `ChatEvent`.

### Thêm một loại tài liệu (ví dụ Slides)

1. Cài `DocumentCompiler` cho loại `slides` (biên dịch, tệp nguồn nào cần build lại, PDF ra ở đâu,
   ghi chú cho AGENTS.md) trong `infrastructure/`.
2. Đăng ký trong `compose` ở `lib.rs`: `Compilers::default().with(…).with(Arc::new(SlidesCompiler))`.
3. Thêm mẫu `content/resources/templates/<id>/template.json` (repo riêng `officellm-plugins`, gắn vào `content/`) với `"kind": "slides"`.
4. Bật `ready: true` cho mục `slides` trong `src/features/home/docKinds.tsx`.

### Thay kho lưu

Cài `ProjectStore` (hoặc `RecentStore`, `TemplateCatalog`) khác rồi đổi trong `compose`.

## Kiểm tra

```bash
cd src-tauri && cargo test && cargo clippy
npx tsc --noEmit
```
