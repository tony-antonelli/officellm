# OfficeLLM backend

Cloudflare Worker (Hono) cho đăng nhập và dữ liệu đám mây của OfficeLLM.

| Binding | Dùng cho |
|---|---|
| D1 `DB` | người dùng, liên kết Google/GitHub, phiên đăng nhập, cài đặt đồng bộ |
| KV `KV` | trạng thái OAuth (10 phút), mã đổi phiên một lần (2 phút), cache phiên (5 phút) |
| R2 `BUCKET` | tệp của từng người dùng, dưới `users/<id>/`; gói skill của Market, dưới `market/skills/<id>/<version>.zip`; gói plugin dưới `market/plugins/<id>/<platform>/<version>.zip` |

## Luồng đăng nhập từ app desktop

1. App mở cổng loopback `127.0.0.1:<port>`, tạo `state` và PKCE `verifier`, rồi mở trình duyệt tới
   `GET /auth/<google|github>/start?port=&state=&challenge=`.
2. Worker lưu yêu cầu vào KV và chuyển sang Google/GitHub.
3. `GET /auth/<provider>/callback` đổi `code` lấy hồ sơ, tạo hoặc liên kết người dùng (cùng email đã xác minh thì gộp),
   rồi chuyển về `http://127.0.0.1:<port>/callback?code=&state=`.
4. App gọi `POST /auth/exchange {code, verifier, device}` và nhận `token` (`olm_…`). D1 chỉ lưu SHA-256 của token.

## API

- `GET /health`, `GET /auth/providers`
- `POST /auth/logout`
- `GET|PATCH|DELETE /v1/me` (xoá tài khoản xoá luôn phiên và tệp R2)
- `GET|PUT /v1/me/settings` (JSON object, tối đa 64 KB)
- `GET /v1/files?prefix=&cursor=`, `PUT|GET|DELETE /v1/files/<path>` (giới hạn `MAX_UPLOAD_MB`, hỗ trợ `If-Match`)

Đồng bộ dự án (migration `0003_projects.sql`). Mỗi dự án có một `head`; mỗi phiên bản là bản đồ
`đường dẫn → sha256` cùng `meta` (tên, loại, tệp chính, tri thức, tài nguyên). Nội dung tệp nằm ở R2
`projects/<id>/blobs/<sha256>`.

- `GET|POST /v1/projects`, `GET|PATCH|DELETE /v1/projects/<id>` (xoá chỉ dành cho chủ sở hữu)
- `POST /v1/projects/<id>/blobs/missing` `{hashes}` → `{missing}`; `PUT|GET /v1/projects/<id>/blobs/<sha256>`
  (server kiểm tra SHA-256 của thân)
- `GET /v1/projects/<id>/head` → `{project, head}`; `GET /v1/projects/<id>/versions[/<vid>]`
- `POST /v1/projects/<id>/versions` `{parent, message, meta, files}`: chỉ nhận khi `parent` bằng `head` hiện tại,
  nếu không trả 409 `{error: "conflict", head}` để app gộp rồi đẩy lại; mọi blob phải đã có
- `GET /v1/projects/<id>/members`, `PATCH|DELETE /v1/projects/<id>/members/<uid>` (thành viên tự rời được; chỉ chủ dự án
  thấy email của người khác)
- `GET /v1/projects/<id>/events?before=&limit=&kind=&actor=`: nhật ký thao tác của dự án, mới nhất trước, phân trang
  theo `id`. Máy chủ tự ghi khi nhận phiên bản mới (so với phiên bản cha: thêm, sửa, xóa Kiến thức, Tài nguyên, kỹ
  năng, plugin, đổi tên, sửa tệp) và khi mời, tham gia, đổi quyền, rời hay bị mời ra. Bảng `project_events` chỉ
  ghi thêm (trigger chặn `UPDATE`); bản ghi chỉ mất khi xóa cả dự án.
- `POST /v1/projects/<id>/invites` `{role}` → `{id, token, role, expiresAt}` (mã `inv_…`, dùng nhiều lần trong 7 ngày);
  `GET /v1/projects/<id>/invites` → danh sách kèm `uses`, `expired`; `DELETE /v1/projects/<id>/invites/<id>` thu hồi;
  `POST /v1/invites/accept` `{token}`
- `POST /v1/projects/<id>/seen` đánh dấu đã xem; `GET /v1/projects` trả thêm `unread` cho từng dự án.
- Bình luận theo dòng (migration `0007_comments.sql`): `GET /v1/projects/<id>/comments?path=` (xem được từ `viewer`),
  `POST /v1/projects/<id>/comments` `{path, line, body}` và `PATCH|DELETE /v1/projects/<id>/comments/<cid>` (cần `commenter`).
  Người viết tự sửa/xoá bình luận của mình; chủ dự án xoá được bình luận của người khác.
- Quyền: `owner`, `editor` ghi được; `commenter` bình luận; `viewer` chỉ đọc. Người ngoài dự án nhận 404.
- Giới hạn 200 MB cho tổng nội dung một phiên bản, mỗi tệp tối đa 100 MB (`MAX_UPLOAD_MB`). Blob có thể gửi nén với `x-blob-encoding: gzip`; server giải nén để
  kiểm tra SHA-256, lưu bản nén và trả lại kèm header đó.
- Dọn dẹp: khi số phiên bản vượt 90, server giữ 50 phiên bản mới nhất cùng bản cuối của mỗi ngày trong 30 ngày, xoá các
  phiên bản còn lại và blob không phiên bản nào dùng (chỉ blob tải lên quá 1 giờ, để không đụng lượt đẩy đang dở).
- `GET /v1/projects/<id>/live?device=` (WebSocket, quyền xem trở lên): mỗi dự án là một Durable Object `ProjectRoom`.
  Server gửi `{type:"presence", people}` khi có người vào, ra hoặc đổi tệp đang xem, và `{type:"head", head, author}`
  sau mỗi phiên bản mới. Client gửi `{type:"focus", file}`; `ping` được trả `pong` mà không đánh thức DO. Thành viên
  bị gỡ bị đóng kết nối với mã 4003.

- `GET /v1/market/skills?q=`, `GET /v1/market/skills/<id>`, `GET /v1/market/skills/<id>/archive` (công khai;
  archive trả kèm `x-skill-version` và `x-skill-sha256`, app kiểm tra SHA-256 trước khi cài)
- `PUT|DELETE /admin/market/skills/<id>` (cần `Authorization: Bearer <ADMIN_TOKEN>`; thân là tệp zip, metadata trong
  header `x-skill-meta`; khi `ADMIN_TOKEN` chưa đặt, route trả 404)
- `GET /v1/market/plugins?q=&platform=&lang=`, `GET /v1/market/plugins/<id>`,
  `GET /v1/market/plugins/<id>/archive?platform=<os-arch>` (công khai). Mỗi plugin có thể có nhiều bản build, mỗi
  nền tảng một bản (`darwin-aarch64`, `windows-x86_64`, …) hoặc một bản `any`; archive trả bản đúng nền tảng, không
  có thì trả `any`, không có nữa thì 404 `no_build`. Header `x-plugin-version`, `x-plugin-platform`,
  `x-plugin-sha256`.
- `PUT /admin/market/plugins/<id>?platform=<os-arch|any>` (metadata trong header `x-plugin-meta`, tối đa 95 MB),
  `DELETE /admin/market/plugins/<id>/archive?platform=`, `DELETE /admin/market/plugins/<id>`. Đăng phiên bản mới
  sẽ xoá các bản build của phiên bản cũ.

- `GET /v1/app/release/<os-arch>/<phiên bản đang chạy>?channel=stable` (công khai, migration `0009_app_releases.sql`):
  trả JSON theo định dạng updater của Tauri (`version`, `notes`, `pub_date`, `url`, `signature`) nếu có bản mới hơn cho
  nền tảng đó, không thì 204. `GET /v1/app/releases/<id>/<tên tệp>` trả tệp cập nhật.
- `GET|PUT /admin/app/releases` (thân là tệp cập nhật, metadata trong header `x-release-meta`, tối đa 95 MB),
  `PATCH|DELETE /admin/app/releases/<id>` (`{enabled, notes}`).

Các route `/v1/*` còn lại cần `Authorization: Bearer <token>`.

## Market skill

`scripts/market-skills.json` liệt kê các skill đưa lên Market (tiêu đề, tóm tắt, thẻ) và thư mục nguồn. Phiên bản là
`1.0.0-<8 ký tự sha256 của nội dung>`, nên chỉ skill có thay đổi mới đổi phiên bản.

```bash
npx wrangler secret put ADMIN_TOKEN --env staging
MARKET_API=https://officellm-api-staging.<subdomain>.workers.dev ADMIN_TOKEN=<token> npm run market:publish
npm run market:publish -- --dry-run
npm run market:publish -- --only=academic-prose
```

## Market plugin

`scripts/market-plugins.json` liệt kê các plugin (thư mục nguồn mặc định `resources/plugins/<id>`, mỗi thư mục có
`plugin.json`). Nếu thư mục có `platforms/<os-arch>/`, mỗi thư mục con đó được trộn với phần chung thành một bản
build riêng (thường để đặt `bin/` của từng hệ điều hành); không có thì chỉ đăng một bản `any`.

```bash
npm run db:migrate:staging
MARKET_API=https://officellm-api-staging.<subdomain>.workers.dev ADMIN_TOKEN=<token> npm run market:plugins
npm run market:plugins -- --dry-run --only=uml
```

## Cập nhật ứng dụng

App tự kiểm tra bản mới 20 giây sau khi mở rồi cứ 6 giờ một lần, hiện thông báo "Cập nhật và mở lại"; Cài đặt →
Giới thiệu cũng có nút kiểm tra. Gói cập nhật được ký bằng khóa riêng ở `~/.tauri/officellm-updater.key` (không nằm
trong repo, mất khóa thì máy đã cài sẽ không nhận được bản mới); khóa công khai nằm trong `src-tauri/tauri.conf.json`.
Các lệnh `app:build*` tự dùng khóa này và sinh thêm `.app.tar.gz`/`-setup.exe` kèm `.sig`.

Một lệnh làm cả quy trình: tăng phiên bản, build bộ cài (trên macOS là bản mac và bản Windows qua `cargo-xwin`),
rồi đăng gói cập nhật. Build lỗi thì phiên bản được trả về như cũ. `ADMIN_TOKEN` lấy từ môi trường hoặc
`cloudflare/backend/.env`; địa chỉ API lấy từ `OFFICELLM_API_STAGING` hoặc `PUBLIC_URL` trong `wrangler.jsonc`.

```bash
npm run app:ship:stg -- --notes "Sửa lỗi sync plugin"
npm run app:ship:stg -- minor --notes "..."
npm run app:ship:stg -- 0.2.0 --targets windows
npm run app:ship:stg -- --dry-run
```

Từng bước riêng lẻ khi cần:

```bash
npm run app:release -- bump 0.1.2
npm run app:build:stg
set -a && . cloudflare/backend/.env && set +a && npm run app:release:stg -- publish --notes "..."
npm run app:release:stg -- list
```

Máy chỉ nhận bản có phiên bản lớn hơn bản đang chạy, nên mỗi lần đăng phải tăng phiên bản. Tắt một bản lỗi bằng
`npm run app:release:stg -- disable <id>`; máy chưa cập nhật sẽ nhận bản lớn nhất còn bật.

## Chạy local

```bash
npm install
cp .dev.vars.example .dev.vars
npm run db:migrate:local
npm run dev
```

App desktop mặc định gọi `http://127.0.0.1:8787`. Đặt `OFFICELLM_API` (lúc build hoặc lúc chạy) để trỏ sang máy chủ khác.

## Môi trường

| | local | staging | production |
|---|---|---|---|
| Worker | `wrangler dev` | `officellm-api-staging` (workers.dev) | `officellm-api-production` (custom domain `api.<domain>`) |
| D1 | `officellm` | `officellm-staging` | `officellm-production` |
| KV | local | KV staging | KV production |
| R2 | `officellm-files` | `officellm-files-staging` | `officellm-files-production` |
| Phiên đăng nhập | 90 ngày | 30 ngày | 90 ngày |

Mỗi môi trường có tài nguyên, secret và OAuth app riêng. Binding trong `env.*` không kế thừa từ cấu hình gốc.

## Triển khai staging

Xác thực Wrangler bằng `npx wrangler login`, hoặc trong CI đặt `CLOUDFLARE_API_TOKEN` và `CLOUDFLARE_ACCOUNT_ID`
(token cần quyền Workers Scripts, D1, Workers KV Storage, Workers R2 Storage ở mức Edit).

```bash
npx wrangler d1 create officellm-staging
npx wrangler kv namespace create officellm-staging
npx wrangler r2 bucket create officellm-files-staging
```

Trong `wrangler.jsonc`, mục `env.staging`, thay `REPLACE_STAGING_D1_ID`, `REPLACE_STAGING_KV_ID` và
`REPLACE_SUBDOMAIN` (subdomain workers.dev của tài khoản, xem bằng `npx wrangler whoami` hoặc trên dashboard).

Tạo OAuth app riêng cho staging với callback:
`https://officellm-api-staging.<subdomain>.workers.dev/auth/google/callback` (Google, loại Web application) và
`.../auth/github/callback` (GitHub OAuth App, mỗi app chỉ có một callback URL).

```bash
npx wrangler secret put GOOGLE_CLIENT_ID --env staging
npx wrangler secret put GOOGLE_CLIENT_SECRET --env staging
npx wrangler secret put GITHUB_CLIENT_ID --env staging
npx wrangler secret put GITHUB_CLIENT_SECRET --env staging
npm run db:migrate:staging
npm run deploy:staging
```

Có thể bỏ trống cặp Google hoặc GitHub; nhà cung cấp thiếu secret sẽ không hiện trong `/auth/providers`.

Build app trỏ vào staging (từ thư mục gốc repo):

```bash
OFFICELLM_API_STAGING=https://officellm-api-staging.<subdomain>.workers.dev npm run app:build:stg
```

## Triển khai production

Giống staging với hậu tố `production`, `--env production`, `npm run db:migrate:production`,
`npm run deploy:production`. Thay `REPLACE_DOMAIN` bằng domain đã thêm vào Cloudflare; Worker gắn custom domain
`api.<domain>`. App build bằng `OFFICELLM_API_PRODUCTION=https://api.<domain> npm run app:build:prod`.

## Kiểm thử

```bash
npm run typecheck
npm test
```
