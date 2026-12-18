# Đề kiểm tra, đề thi trong OfficeLLM

Loại tài liệu `exam` xuất hiện khi tạo tài liệu Docs. Mẫu **Đề kiểm tra có đáp án** (`de-thi`) cài skill `soan-de` riêng cho dự án. Mẫu và skill dùng tiếng Việt. Ví dụ Toán 7 có hai câu trắc nghiệm, một câu tự luận, ma trận 10 điểm, đáp án và điểm thành phần.

## Thêm mẫu của giáo viên

- Đưa tài liệu tham khảo đã được phép phân phối vào `skills/soan-de/references/mau-de/<mon-lop-ky-kiem-tra>/`. Ghi nguồn, quy cách và cách sử dụng trong `README.md` của mẫu. Khi chỉ dùng cho một dự án, đính kèm tài liệu trực tiếp trong dự án đó.
- Để thay ví dụ trong mẫu tạo dự án, sửa `templates/de-thi/files/`. Giữ `thong-tin.tex` cho tiêu đề, môn/lớp, thời lượng và thang điểm. Giữ `cau-hoi.tex` cho nội dung phát đề. Đặt ma trận, đáp án và hướng dẫn chấm trong `huong-dan-cham.tex`.
- `main.tex` là bản xem trước và PDF học sinh. `giao-vien.tex` dùng chung bộ câu hỏi và định dạng (`dinh-dang.tex`), rồi thêm phụ lục chấm. Khi phát đề, chỉ gửi PDF học sinh. Tệp `.oflm` và mã nguồn LaTeX chứa tài liệu giáo viên.

## Kiểm tra Market cục bộ

Các lệnh dưới đây chạy từ gốc repo. Cần dependency của backend, Rust, `zip`, Tectonic và `pdftotext`. Nếu cần cài dependency, đặt cache npm trong repo, ví dụ `npm --prefix cloudflare/backend ci --cache "$PWD/node_modules/.cache/npm"`.

```sh
export EXAM_RUN="$PWD/node_modules/.cache/market-exam"
mkdir -p "$EXAM_RUN"/{tmp,config,cache,tectonic,wrangler}
export TMPDIR="$EXAM_RUN/tmp"
export GIT_CEILING_DIRECTORIES="$EXAM_RUN"
export XDG_CONFIG_HOME="$EXAM_RUN/config"
export XDG_CACHE_HOME="$EXAM_RUN/cache"
export TECTONIC_CACHE_DIR="$EXAM_RUN/tectonic"
export WRANGLER_LOG_PATH="$EXAM_RUN/wrangler"
export WRANGLER_SEND_METRICS=false

cloudflare/backend/node_modules/.bin/wrangler --cwd cloudflare/backend \
  d1 migrations apply officellm --local --persist-to "$EXAM_RUN/wrangler/state"
cloudflare/backend/node_modules/.bin/wrangler --cwd cloudflare/backend \
  dev --local --ip 127.0.0.1 --port 8787 \
  --var ADMIN_TOKEN:market-exam-local --persist-to "$EXAM_RUN/wrangler/state"
```

Trong terminal thứ hai, đặt lại các biến `EXAM_RUN`, `TMPDIR` và `TECTONIC_CACHE_DIR` như trên rồi chạy:

```sh
export MARKET_API=http://127.0.0.1:8787
export ADMIN_TOKEN=market-exam-local
node cloudflare/backend/scripts/publish-skills.mjs \
  --config=docs/market-exam/skills.json --only=soan-de
node cloudflare/backend/scripts/publish-templates.mjs \
  --config=docs/market-exam/templates.json --only=de-thi
curl -fsS "$MARKET_API/v1/market/catalog"
curl -fsS "$MARKET_API/v1/market/skills?docType=exam"
OFFICELLM_API="$MARKET_API" cargo test --manifest-path src-tauri/Cargo.toml --locked --lib \
  market_exam_exports_student_and_teacher_copies -- --ignored --nocapture
```

Test dùng Market thật trên loopback, tải và tạo tệp `.oflm`, kiểm tra skill theo phiên bản đã cài trong dự án và xuất hai PDF. Thư mục in ở cuối test chứa dự án và hai bản xuất. Test đọc nội dung PDF để kiểm tra câu hỏi có ở cả hai bản và phần chấm chỉ xuất hiện ở bản giáo viên.

Để chạy desktop với Market cục bộ, khi đã khởi tạo submodule `content` theo hướng dẫn repo, chạy `OFFICELLM_API=http://127.0.0.1:8787 npm run app:dev`. Nếu checkout không có submodule nội dung riêng, có thể chạy Vite và build app với cấu hình dev tối thiểu trong hai terminal:

```sh
npm run dev -- --host 127.0.0.1
```

```sh
TAURI_CONFIG='{"identifier":"app.officellm.desktop.market-exam","build":{"devUrl":"http://127.0.0.1:1420"},"app":{"windows":[{"title":"OfficeLLM Market Exam","width":1440,"height":900}]}}' \
  cargo build --manifest-path src-tauri/Cargo.toml --locked --bin officellm
OFFICELLM_API=http://127.0.0.1:8787 src-tauri/target/debug/officellm
```

Desktop dùng thư mục dữ liệu ứng dụng và cache của hệ điều hành. Cấu hình tối thiểu có định danh riêng để chạy thử độc lập.

Chọn **Tài liệu mới → Đề kiểm tra, đề thi → Đề kiểm tra có đáp án**. Trong dự án, mở **Kỹ năng** để kiểm tra `soan-de` ở phạm vi dự án. Trong khung xem PDF, chọn **Xuất → PDF học sinh** rồi **Xuất → PDF giáo viên**. Mở hai tệp vừa lưu và kiểm tra chữ tiếng Việt, công thức, số câu, điểm và phụ lục.

## Bàn giao staging

Người giữ quyền Market chạy từ checkout nhánh `feat/teacher-exam-market`. Dùng `MARKET_API` trỏ đúng URL API staging và `ADMIN_TOKEN` hiện có của môi trường đó. Các cấu hình trong thư mục này chứa đúng gói đề thi và dùng chung hai script publish của backend.

1. Chạy hai lệnh đóng gói ở trên với `--dry-run` để xem ID, phiên bản và số tệp. Soát nội dung mẫu được phép phân phối trước khi xuất bản.
2. Áp dụng migration `0018_exam_doc_type.sql` cho D1 staging theo quy trình của backend (`npm --prefix cloudflare/backend run db:migrate:staging`). Migration thêm mục `exam` vào catalog hiện có.
3. Với `MARKET_API` và `ADMIN_TOKEN` của staging đã được đặt, chạy lại hai lệnh publish với `--config` và `--only` như trên. Publish `soan-de` trước, sau đó publish `de-thi`.
4. Gọi hai endpoint Market trên staging với `x-officellm-lang: vi`. Kiểm tra catalog có `exam`, `de-thi` có `main: main.tex` và `skills: ["soan-de"]`, và danh sách skill có `soan-de` cho `exam`.
5. Dùng bản OfficeLLM staging có thay đổi trên nhánh để kiểm tra giao diện xuất PDF học sinh và giáo viên. Tạo một dự án mới từ mẫu đã publish để kiểm tra việc tự cài skill và xuất lại hai bản từ dự án đó.
