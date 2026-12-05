# Plugin

Plugin là một thư mục có tệp `plugin.json`, gói các phần mở rộng cho OfficeLLM: menu trên thanh trên cùng, lệnh,
kỹ năng cho AI, công cụ chạy trên máy (script, binary) và panel giao diện. Phần nào cũng có thể không có.

Ví dụ đầy đủ: [`docs/plugins/hello`](plugins/hello).

## Cấp cài đặt

| Cấp | Thư mục | Ghi chú |
|---|---|---|
| Dùng chung | `<app data>/plugins/<tên>` | Có trong mọi dự án trên máy; người dùng tự cài nên được tin cậy ngay. |
| Dự án | `<dự án>/.claude/plugins/<tên>` | Đi kèm dự án khi chia sẻ. Chỉ phần dùng chung được sync; `bin/` và `platforms/` là của từng máy. |

Trạng thái bật/tắt và tin cậy được lưu theo từng máy trong cơ sở dữ liệu của app, không nằm trong dự án.

## Tin cậy

Plugin dự án do người khác thêm (hoặc đã đổi nội dung sau lần tin cậy trước) không chạy được, không góp menu và kỹ
năng, cho đến khi người dùng bấm **Tin cậy**. Dấu vân tay là SHA-256 của mọi tệp trong plugin trừ `bin/` và tệp
nguồn `.officellm-plugin.json`. Plugin cài từ Kho hoặc từ thư mục trên chính máy này được tin cậy ngay.

## `plugin.json`

```json
{
  "name": "uml",
  "title": "Sơ đồ UML",
  "version": "1.0.0",
  "description": "PlantUML kiểu Visual Paradigm",
  "author": "OfficeLLM",
  "api": 1,
  "contributes": {
    "skills": ["skills/uml"],
    "commands": [],
    "menus": [],
    "panels": [],
    "binaries": [],
    "requires": []
  }
}
```

- `name`: chữ thường, số, `-`, `_`; phải trùng tên thư mục và mã trên Kho.
- `api`: phiên bản API plugin; app hiện hỗ trợ `1`. Plugin cần API mới hơn sẽ báo lỗi và không chạy.
- `skills`: các thư mục có `SKILL.md`. Bỏ trống thì app lấy mọi thư mục con của `skills/`. Kỹ năng của plugin đang
  bật và được tin cậy được đưa vào hướng dẫn của AI ở mọi lượt chat, giống kỹ năng dùng chung.

### Lệnh

```json
{ "id": "render", "title": "Vẽ lại sơ đồ", "description": "…", "when": "project",
  "run": { "kind": "exec", "program": "${bin:java}", "args": ["-jar", "${plugin}/bin/plantuml.jar", "${project}"],
           "cwd": "${project}", "timeoutSecs": 120 } }
```

`run.kind`:

- `exec`: chạy chương trình, đợi xong rồi hiện kết quả (stdout, stderr, mã thoát). `program` là tên trong PATH
  (`node`, `python3`), đường dẫn tương đối trong plugin (`scripts/run.sh`) hoặc biến. `cwd` mặc định là thư mục dự
  án, không có dự án thì là thư mục plugin. `timeoutSecs` mặc định 120, tối đa 1800; quá hạn thì bị dừng.
- `prompt`: gửi `text` vào khung chat của dự án đang mở.
- `panel`: mở panel có `id` bằng `panel`.

`when`: `project` (mặc định, cần mở dự án) hoặc `always`.

Biến dùng được trong `program`, `args`, `cwd` và `text`: `${plugin}`, `${project}`, `${file}`, `${platform}`,
`${bin:<id>}`. Biến không có giá trị lúc chạy làm lệnh báo lỗi thay vì chạy với chuỗi rỗng.

Chương trình nhận thêm biến môi trường `OFFICELLM_PLUGIN_DIR`, `OFFICELLM_PROJECT`, `OFFICELLM_FILE`,
`OFFICELLM_PLATFORM`, `OFFICELLM_LANG`.

### Menu

```json
{ "id": "uml", "title": "UML", "items": [{ "command": "render" }, { "separator": true }, { "command": "preview" }] }
```

Mỗi menu thành một nút trên thanh trên cùng, cạnh tài khoản. Mục trỏ tới lệnh không có làm plugin bị báo lỗi.

### Binary và yêu cầu

```json
"binaries": [{ "id": "java", "platforms": { "darwin-aarch64": "bin/jre/bin/java", "windows-x86_64": "bin/jre/bin/java.exe", "any": "bin/fallback" } }],
"requires": [{ "program": "node", "hint": "Cài Node.js 18 trở lên" }]
```

Nền tảng có dạng `<os>-<arch>`: `darwin-aarch64`, `darwin-x86_64`, `windows-x86_64`, `linux-x86_64`; `any` dùng khi
không có khóa riêng. Binary thiếu trên máy hiện tại hoặc chương trình trong `requires` không có trong PATH được liệt
kê ở trang Plugin, và lệnh `exec` sẽ không chạy. Plugin dự án nhận qua sync không có `bin/`: khi bấm **Tin cậy**, app tự tải
riêng thư mục `bin/` đúng nền tảng của máy này từ Kho, không đụng tới phần dùng chung. Nếu lúc đó không tải được,
nút **Tải lại cho máy này** sẽ thử lại.

### Panel

```json
{ "id": "preview", "title": "Xem trước", "entry": "ui/index.html" }
```

Panel là trang HTML trong plugin, mở ở khung bên phải trong `iframe` sandbox (`allow-scripts allow-same-origin
allow-forms`), tải từ thư mục plugin qua giao thức tệp của app, không qua cửa sổ chính, nên không gọi được lệnh của app.
Đường dẫn tương đối trong trang (`style.css`, `panel.js`) trỏ tới thư mục của `entry`. Trang nói chuyện với app qua `postMessage`; mọi tin nhắn có `officellm: 1`:

| Hướng | Tin nhắn | Ý nghĩa |
|---|---|---|
| app → panel | `{type: "context", project, lang, plugin}` | Gửi khi panel tải xong |
| panel → app | `{type: "run", id, command}` | Chạy một lệnh **của chính plugin này** |
| panel → app | `{type: "prompt", id, text}` | Gửi prompt vào chat của dự án |
| panel → app | `{type: "close"}` | Đóng panel |
| app → panel | `{type: "result", id, ok, result?, error?}` | Trả lời `run` và `prompt` |

## Chia theo hệ điều hành

Thư mục nguồn có thể có `platforms/<os-arch>/` (ví dụ `platforms/windows-x86_64/bin/jre`). Khi cài từ thư mục hay tệp
zip, app chỉ trộn thư mục của nền tảng máy này vào plugin rồi bỏ cả `platforms/`; Kho cũng đóng gói riêng từng nền
tảng. Vì vậy dự án không bao giờ chứa binary của hệ điều hành khác, và Kho chỉ hiện plugin có bản cho máy đang dùng.

## Cài khi đang viết plugin

Trang **Plugin** (thanh bên trái của dự án, hoặc Cài đặt → Plugin) có **Cài từ thư mục…** và **Cài từ tệp .zip…**.
Gói zip có thể chứa thẳng `plugin.json` hoặc một thư mục bọc ngoài. Cài lại cùng tên sẽ thay bản cũ.

## Kho plugin

Backend lưu mỗi plugin với nhiều bản build theo nền tảng (xem `cloudflare/backend/README.md`, mục Market plugin).
Thư mục nguồn của plugin trên Kho là `content/resources/plugins/<tên>` (repo riêng `officellm-plugins`, gắn vào `content/`); nếu có `platforms/<os-arch>/` thì mỗi thư mục con đó
được trộn với phần chung thành một bản build riêng, thường để đặt `bin/` của từng hệ điều hành. App tải bản đúng nền
tảng của máy, không có thì lấy bản `any`, và kiểm tra SHA-256 trước khi cài.
