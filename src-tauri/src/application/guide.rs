use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use super::registry::Compilers;
use crate::domain::catalog::{
    CodeMap, FolderMap, IndexItem, MapNode, SearchStats, SeenTruth, TextCopy, TextStatus,
};
use crate::domain::project::{EntryKind, Manifest, ResourceKind, Truth};
use crate::error::AppResult;
use crate::ports::ProjectStore;

pub const SYSTEM_NOTE: &str = "Bạn đang được gọi từ OfficeLLM, một ứng dụng viết báo cáo: bên trái là khung chat, bên phải là PDF tự build lại mỗi khi một tệp nguồn được lưu. Đọc AGENTS.md ở thư mục dự án để biết nguồn tin cậy, tài nguyên và skill. Nguồn tin cậy đã gắn là sự thật: đọc nó trước khi mô tả, theo nó khi bài viết lệch. Người dùng có thể không rành kỹ thuật: khi trả lời, đừng nêu đường dẫn, tên tệp hay số dòng (kiểu slides/12-hoi-dap.html:3 hay chuong/chuong-2.tex:40). Hãy gọi theo thứ người dùng nhìn thấy: slide thứ mấy, trang mấy, chương hay mục nào, hình hay bảng nào. Chỉ nêu đường dẫn khi người dùng hỏi thẳng. Khi nói với người dùng, gọi nguồn tin cậy là “Kiến thức”, tài nguyên là “Ảnh & tệp”, skill là “kỹ năng”, và nói “tạo PDF” thay cho build hay biên dịch. Trả lời ngắn gọn bằng ngôn ngữ người dùng dùng.";

pub const ASSISTANT_NOTE: &str = "Bạn là trợ lý trong OfficeLLM, ứng dụng viết báo cáo, đồ án và slide bằng LLM cài trên máy. Người dùng đang ở màn hình chính, chưa mở dự án nào. Làm việc thay người dùng bằng các tool mcp__officellm: xem, tạo, mở, đổi tên, xoá dự án; gắn nguồn tin cậy và tài nguyên; tìm, cài, gỡ skill; đổi ngôn ngữ. Khi người dùng muốn bắt đầu viết gì đó, tạo dự án phù hợp rồi mở nó, đưa yêu cầu viết vào tham số prompt để trợ lý của dự án làm tiếp. Không tự tạo hay sửa tệp trong thư mục hiện tại. Thiếu thông tin quan trọng như tên dự án thì đề xuất một tên hợp lý thay vì hỏi dồn. Việc xoá và gỡ do app hỏi xác nhận; người dùng từ chối thì dừng. Trả lời ngắn gọn bằng ngôn ngữ người dùng dùng.";

const CONTEXT_OPEN: &str = "<officellm-context>";
const CONTEXT_CLOSE: &str = "</officellm-context>";
const CONTEXT_TRUTHS: usize = 30;
const MAX_MAPS: usize = 5;
const MAP_LINES: usize = 40;
const DOCS_PER_FOLDER: usize = 40;
const DOCS_LISTED: usize = 8;
const TEXT_INDEX: &str = ".officellm/truth-text/INDEX.md";
const FILE_OUTLINE: usize = 25;
const CODE_CHARS: usize = 3500;
const SYMBOLS_PER_FILE: usize = 3;
const INDEX_FILES: usize = 4000;
const SEARCH_MIN_FILES: usize = 150;
const SEARCH_MIN_BYTES: u64 = 2 * 1024 * 1024;

pub struct Sources<'a> {
    pub present: Vec<&'a Truth>,
    pub missing: Vec<&'a Truth>,
    pub maps: HashMap<String, FolderMap>,
    pub texts: HashMap<String, Vec<TextCopy>>,
    pub code: HashMap<String, CodeMap>,
    pub search: Option<(String, SearchStats)>,
}

fn is_document(path: &str) -> bool {
    let p = path.to_ascii_lowercase();
    p.ends_with(".pdf") || p.ends_with(".docx")
}

fn documents(store: &dyn ProjectStore, truths: &[&Truth]) -> Vec<(String, Vec<PathBuf>)> {
    truths
        .iter()
        .filter_map(|t| {
            let docs = match t.kind {
                EntryKind::File if is_document(&t.path) => vec![PathBuf::from(&t.path)],
                EntryKind::Folder | EntryKind::Project => {
                    store.find_documents(Path::new(&t.path), DOCS_PER_FOLDER)
                }
                _ => vec![],
            };
            (!docs.is_empty()).then(|| (t.path.clone(), docs))
        })
        .collect()
}

fn busy() -> &'static Mutex<HashMap<PathBuf, bool>> {
    static BUSY: OnceLock<Mutex<HashMap<PathBuf, bool>>> = OnceLock::new();
    BUSY.get_or_init(Default::default)
}

fn is_text(path: &str) -> bool {
    Path::new(path)
        .extension()
        .map(|x| {
            let x = x.to_string_lossy().to_ascii_lowercase();
            !is_document(path)
                && !["png", "jpg", "jpeg", "gif", "zip", "pdf", "docx"].contains(&x.as_str())
        })
        .unwrap_or(false)
}

fn index_items(store: &dyn ProjectStore, dir: &Path, m: &Manifest) -> Vec<IndexItem> {
    let src = sources_with_texts(store, dir, m);
    let mut items: Vec<IndexItem> = vec![];
    let mut push = |read: PathBuf, show: String, origin: String| {
        if items.len() < INDEX_FILES && !items.iter().any(|i| i.show == show) {
            items.push(IndexItem { read, show, origin });
        }
    };
    for t in &src.present {
        for c in src.texts.get(&t.path).into_iter().flatten() {
            if c.status == TextStatus::Ready {
                push(dir.join(&c.file), c.file.clone(), c.source.clone());
            }
        }
        match t.kind {
            EntryKind::File if is_text(&t.path) => {
                push(PathBuf::from(&t.path), t.path.clone(), t.path.clone())
            }
            EntryKind::Folder | EntryKind::Project => {
                for f in store.text_files(Path::new(&t.path), INDEX_FILES) {
                    let p = f.to_string_lossy().to_string();
                    push(f, p.clone(), p);
                }
            }
            _ => {}
        }
    }
    items
}

fn mapped_folders(m: &Manifest, src: &Sources) -> Vec<PathBuf> {
    m.truth
        .iter()
        .filter(|t| src.maps.contains_key(&t.path))
        .map(|t| PathBuf::from(&t.path))
        .collect()
}

pub fn sync_sources(store: Arc<dyn ProjectStore>, compilers: Compilers, dir: PathBuf) {
    {
        let mut b = busy().lock().unwrap();
        if let Some(again) = b.get_mut(&dir) {
            *again = true;
            return;
        }
        b.insert(dir.clone(), false);
    }
    std::thread::spawn(move || loop {
        if let Ok(m) = store.load(&dir) {
            let base = sources(store.as_ref(), &m);
            store.code_maps_sync(&dir, &mapped_folders(&m, &base));
            let all: Vec<PathBuf> = documents(store.as_ref(), &base.present)
                .into_iter()
                .flat_map(|(_, d)| d)
                .collect::<HashSet<_>>()
                .into_iter()
                .collect();
            store.text_extract(&dir, &all);
            store.search_sync(&dir, &index_items(store.as_ref(), &dir, &m));
            let src = sources_with_texts(store.as_ref(), &dir, &m);
            let _ = write_guide(store.as_ref(), &compilers, &dir, &m, &src);
        }
        let mut b = busy().lock().unwrap();
        if b.get(&dir) == Some(&true) {
            b.insert(dir.clone(), false);
        } else {
            b.remove(&dir);
            break;
        }
    });
}

pub fn settle(dir: &Path, timeout: std::time::Duration) -> bool {
    let start = std::time::Instant::now();
    while busy().lock().unwrap().contains_key(dir) {
        if start.elapsed() > timeout {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    true
}

pub fn sources_with_texts<'a>(
    store: &dyn ProjectStore,
    dir: &Path,
    m: &'a Manifest,
) -> Sources<'a> {
    let mut src = sources(store, m);
    for (path, docs) in documents(store, &src.present) {
        src.texts.insert(path, store.text_lookup(dir, &docs));
    }
    for f in mapped_folders(m, &src) {
        if let Some(code) = store.code_map(dir, &f) {
            src.code.insert(f.to_string_lossy().to_string(), code);
        }
    }
    if !src.present.is_empty() {
        if let (Some(cmd), Some(st)) = (store.search_command(), store.search_stats(dir)) {
            if st.files >= SEARCH_MIN_FILES || st.bytes >= SEARCH_MIN_BYTES {
                src.search = Some((cmd, st));
            }
        }
    }
    src
}

impl Sources<'_> {
    pub fn seen(&self) -> Vec<SeenTruth> {
        self.present
            .iter()
            .map(|t| SeenTruth {
                path: t.path.clone(),
                description: t.description.clone(),
            })
            .collect()
    }
}

pub fn sources<'a>(store: &dyn ProjectStore, m: &'a Manifest) -> Sources<'a> {
    let paths: Vec<String> = m.truth.iter().map(|t| t.path.clone()).collect();
    let stats = store.stat(&paths);
    let mut present = vec![];
    let mut missing = vec![];
    for (t, st) in m.truth.iter().zip(stats) {
        if t.inactive {
            continue;
        }
        if st.exists {
            present.push(t);
        } else {
            missing.push(t);
        }
    }
    let maps = present
        .iter()
        .filter(|t| t.kind != EntryKind::File)
        .take(MAX_MAPS)
        .map(|t| (t.path.clone(), store.folder_map(Path::new(&t.path))))
        .collect();
    Sources {
        present,
        missing,
        maps,
        texts: HashMap::new(),
        code: HashMap::new(),
        search: None,
    }
}

fn render_code(code: &CodeMap) -> String {
    if code.files.is_empty() {
        return String::new();
    }
    let more = if code.truncated { "+" } else { "" };
    let mut s = format!(
        "  Ký hiệu chính ({}{more} tệp mã, xếp theo mức được tệp khác dùng; số trong ngoặc ≈ số tệp nhắc tới):\n",
        code.scanned
    );
    let mut used = 0;
    let mut hidden = 0;
    for f in &code.files {
        let syms = f
            .symbols
            .iter()
            .take(SYMBOLS_PER_FILE)
            .map(|x| format!("`{}` ({})", x.sig, x.refs))
            .collect::<Vec<_>>()
            .join(", ");
        let extra = f.symbols.len().saturating_sub(SYMBOLS_PER_FILE);
        let tail = if extra > 0 {
            format!(" +{extra}")
        } else {
            String::new()
        };
        let line = format!("    - `{}`: {syms}{tail}\n", f.path);
        if used + line.len() > CODE_CHARS {
            hidden += 1;
            continue;
        }
        used += line.len();
        s.push_str(&line);
    }
    if hidden > 0 {
        s.push_str(&format!("    - … còn {hidden} tệp có ký hiệu\n"));
    }
    s
}

fn text_line(c: &TextCopy) -> String {
    match c.status {
        TextStatus::Ready => format!("bản chữ `{}` ({} trang)", c.file, c.pages),
        TextStatus::NoText => "PDF ảnh, không có lớp chữ, phải đọc tệp gốc".into(),
        TextStatus::Failed => "không trích được chữ, đọc tệp gốc".into(),
        TextStatus::Pending => "bản chữ đang được tạo, tạm đọc tệp gốc".into(),
    }
}

fn render_texts(t: &Truth, copies: &[TextCopy]) -> String {
    if t.kind == EntryKind::File {
        let Some(c) = copies.first() else {
            return String::new();
        };
        let mut s = format!("  Đọc: {}\n", text_line(c));
        let lines = c.outline_lines(FILE_OUTLINE);
        if !lines.is_empty() {
            s.push_str("  Mục lục:\n");
            for l in lines {
                s.push_str(&format!("    {l}\n"));
            }
        }
        return s;
    }
    let ready = copies
        .iter()
        .filter(|c| c.status == TextStatus::Ready)
        .count();
    let mut s = format!(
        "  Tài liệu PDF/DOCX: {} tệp, {ready} có bản chữ (danh sách đủ ở `{TEXT_INDEX}`):\n",
        copies.len()
    );
    let root = t.path.trim_end_matches('/');
    let mut order: Vec<&TextCopy> = copies.iter().collect();
    order.sort_by(|a, b| b.pages.cmp(&a.pages).then(a.source.cmp(&b.source)));
    for c in order.into_iter().take(DOCS_LISTED) {
        let rel = c
            .source
            .strip_prefix(root)
            .map(|r| r.trim_start_matches('/'))
            .unwrap_or(&c.source);
        s.push_str(&format!("    - `{rel}` → {}\n", text_line(c)));
    }
    if copies.len() > DOCS_LISTED {
        s.push_str(&format!("    - … còn {} tệp\n", copies.len() - DOCS_LISTED));
    }
    s
}

pub fn write_guide(
    store: &dyn ProjectStore,
    compilers: &Compilers,
    dir: &Path,
    m: &Manifest,
    src: &Sources,
) -> AppResult<()> {
    let notes = compilers.for_kind(m.kind())?.agent_notes(m);
    let skills = store.list_skills(dir);
    let links = linked_projects(store, compilers, src);
    store.write_agent_guide(dir, &agents_md(m, &notes, &skills, src, &links))
}

pub fn linked_projects(
    store: &dyn ProjectStore,
    compilers: &Compilers,
    src: &Sources,
) -> HashMap<String, String> {
    src.present
        .iter()
        .filter(|t| t.kind == EntryKind::Project)
        .filter_map(|t| {
            let dir = Path::new(&t.path);
            let linked = store.load(dir).ok()?;
            let compiler = compilers.for_kind(linked.kind()).ok();
            let label = compiler
                .as_ref()
                .map(|c| c.label().to_string())
                .unwrap_or_else(|| linked.kind().to_string());
            let output = compiler
                .map(|c| c.output(dir, &linked))
                .and_then(|o| {
                    o.strip_prefix(dir)
                        .ok()
                        .map(|r| r.to_string_lossy().to_string())
                })
                .map(|o| format!(", bản xuất `{o}`"))
                .unwrap_or_default();
            Some((
                t.path.clone(),
                format!(
                    "  Dự án \"{}\" ({label}): tệp chính `{}`{output}. Lấy nội dung, số liệu và thuật ngữ từ tệp nguồn của dự án này; chỉ đọc, không sửa nó.\n",
                    linked.name,
                    linked.main_file()
                ),
            ))
        })
        .collect()
}

fn map_depth(nodes: &[MapNode]) -> usize {
    let mut depth = 0;
    while nodes.iter().filter(|n| n.depth <= depth + 1).count() <= MAP_LINES
        && nodes.iter().any(|n| n.depth > depth)
    {
        depth += 1;
    }
    depth.max(1)
}

fn render_map(map: &FolderMap) -> String {
    let Some(root) = map.nodes.first() else {
        return String::new();
    };
    let more = if map.truncated { "+" } else { "" };
    let mut s = format!("  Sơ đồ: {}{more} tệp", root.files);
    if !root.key.is_empty() {
        s.push_str(&format!("; đọc trước: {}", ticks(&root.key)));
    }
    s.push('\n');
    let depth = map_depth(&map.nodes);
    let mut hidden = 0;
    let mut shown = 0;
    for n in map.nodes.iter().skip(1) {
        if n.depth > depth || shown >= MAP_LINES {
            hidden += 1;
            continue;
        }
        shown += 1;
        s.push_str(&format!(
            "{}- `{}/` {} tệp",
            "  ".repeat(n.depth + 1),
            n.name,
            n.files
        ));
        if !n.key.is_empty() {
            s.push_str(&format!(" · {}", ticks(&n.key)));
        }
        s.push('\n');
    }
    if hidden > 0 {
        s.push_str(&format!("    - … còn {hidden} thư mục con\n"));
    }
    s
}

fn ticks(names: &[String]) -> String {
    names
        .iter()
        .map(|n| format!("`{n}`"))
        .collect::<Vec<_>>()
        .join(", ")
}

pub fn truth_changes(before: &[SeenTruth], src: &Sources) -> Option<String> {
    let now = src.seen();
    let mut lines = vec![];
    for t in &now {
        match before.iter().find(|b| b.path == t.path) {
            None => lines.push(format!(
                "- Gắn thêm: {}{}",
                t.path,
                with_desc(&t.description, " — ")
            )),
            Some(b) if b.description != t.description => lines.push(format!(
                "- Đổi mô tả: {}{}",
                t.path,
                with_desc(&t.description, " — ")
            )),
            _ => {}
        }
    }
    for b in before {
        if now.iter().any(|t| t.path == b.path) {
            continue;
        }
        if src.missing.iter().any(|t| t.path == b.path) {
            lines.push(format!("- Không còn trên máy, bỏ qua: {}", b.path));
        } else {
            lines.push(format!("- Đã gỡ, đừng dựa vào nữa: {}", b.path));
        }
    }
    if lines.is_empty() {
        return None;
    }
    lines.insert(
        0,
        "Nguồn tin cậy đã thay đổi từ lượt trước (OfficeLLM tự thêm):".into(),
    );
    lines.push("Danh sách và sơ đồ đầy đủ ở AGENTS.md, mục Nguồn tin cậy.".into());
    Some(lines.join("\n"))
}

fn with_desc(desc: &str, sep: &str) -> String {
    if desc.is_empty() {
        String::new()
    } else {
        format!("{sep}{desc}")
    }
}

fn entry_label(k: EntryKind) -> &'static str {
    match k {
        EntryKind::Folder => "thư mục",
        EntryKind::File => "tệp",
        EntryKind::Project => "dự án OfficeLLM",
    }
}

fn resource_label(k: ResourceKind) -> &'static str {
    match k {
        ResourceKind::Image => "image",
        ResourceKind::Link => "link",
        ResourceKind::File => "file",
    }
}

pub fn agents_md(
    m: &Manifest,
    work_notes: &str,
    skills: &[String],
    src: &Sources,
    links: &HashMap<String, String>,
) -> String {
    let mut s = format!(
        "# {}\n\nTệp này do OfficeLLM sinh tự động, sửa trong ứng dụng thay vì sửa tay.\n\n",
        m.name
    );
    s.push_str("## Công việc\n\n");
    s.push_str(work_notes.trim_end());
    s.push_str("\n\nNgười dùng có thể đính kèm đoạn bôi đen hoặc vùng khoanh trên PDF, kèm số trang, mục, tệp và dòng nguồn ước đoán. Hãy tìm đúng chỗ trong nguồn rồi sửa ở đó.\n\n");

    s.push_str("## Nguồn tin cậy\n\n");
    if src.present.is_empty() {
        s.push_str("Chưa gắn nguồn nào.\n\n");
    } else {
        s.push_str("Đây là sự thật của bài viết. Đọc nguồn liên quan trước khi viết hay sửa nội dung mô tả chúng; nếu chữ trong bài, trí nhớ hay lịch sử hội thoại lệch với nguồn thì theo nguồn và nói rõ chỗ lệch. Không bịa số liệu không có trong nguồn.\n\n");
        for t in &src.present {
            s.push_str(&format!(
                "- `{}` ({}){}\n",
                t.path,
                entry_label(t.kind),
                with_desc(&t.description, ": ")
            ));
            if let Some(link) = links.get(&t.path) {
                s.push_str(link);
            }
            if let Some(map) = src.maps.get(&t.path) {
                s.push_str(&render_map(map));
            }
            if let Some(code) = src.code.get(&t.path) {
                s.push_str(&render_code(code));
            }
            if let Some(copies) = src.texts.get(&t.path) {
                s.push_str(&render_texts(t, copies));
            }
        }
        if let Some((cmd, st)) = &src.search {
            s.push_str(&format!(
                "\nTìm trong nguồn: nguồn lớn ({} tệp, {:.1} MB) đã được đánh chỉ mục toàn văn. Khi chưa biết nên đọc tệp nào, chạy từ thư mục dự án:\n\n    {cmd} \"từ khóa hoặc câu hỏi\"\n\nThêm `-n 20` để lấy nhiều kết quả hơn. Mỗi kết quả là `đường-dẫn:dòng` (kèm trang PDF nếu có) và câu khớp; mở đúng chỗ đó rồi đọc quanh. Gõ không dấu vẫn khớp chữ có dấu. Với tên hàm, biến hay chuỗi chính xác thì grep nhanh và chắc hơn.\n",
                st.files,
                st.bytes as f64 / 1_048_576.0
            ));
        }
        if !src.texts.is_empty() {
            s.push_str("\nVới PDF/DOCX, grep và đọc bản chữ trong `.officellm/truth-text/` thay vì mở tệp gốc; mỗi trang PDF bắt đầu bằng dòng `## Trang N` để dẫn số trang.\n");
        }
        s.push('\n');
    }
    if !src.missing.is_empty() {
        s.push_str(&format!(
            "{} nguồn đã gắn không còn trên máy nên bị bỏ qua: {}.\n\n",
            src.missing.len(),
            src.missing
                .iter()
                .map(|t| format!("`{}`", t.path))
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }

    s.push_str("## Tài nguyên dùng trong bài\n\n");
    if m.resources.is_empty() {
        s.push_str("Chưa có.\n\n");
    } else {
        for r in &m.resources {
            let loc = if r.kind == ResourceKind::Link {
                r.url.clone()
            } else {
                format!("`{}`", r.path)
            };
            let title = if r.title.is_empty() {
                "(không tên)"
            } else {
                &r.title
            };
            s.push_str(&format!(
                "- [{}] {title} — {loc}{}\n",
                resource_label(r.kind),
                with_desc(&r.description, ": ")
            ));
        }
        s.push_str("\nẢnh và tệp nằm trong `resources/`.\n\n");
    }

    s.push_str("## Skill viết bài\n\n");
    if skills.is_empty() {
        s.push_str("Không có.\n\n");
    } else {
        s.push_str("Các skill nằm ở `.claude/skills/<tên>/SKILL.md`. Khi việc đang làm khớp mô tả của một skill, đọc SKILL.md của nó và làm theo.\n\n");
        for n in skills {
            s.push_str(&format!("- `{n}`\n"));
        }
        s.push('\n');
    }
    s.push_str("## Cách trả lời\n\nTrả lời bằng ngôn ngữ người dùng đang dùng, ngắn gọn. Người dùng có thể không rành kỹ thuật: khi trả lời, đừng nêu đường dẫn, tên tệp hay số dòng (kiểu slides/12-hoi-dap.html:3 hay chuong/chuong-2.tex:40). Hãy gọi theo thứ người dùng nhìn thấy: slide thứ mấy, trang mấy, chương hay mục nào, hình hay bảng nào. Chỉ nêu đường dẫn khi người dùng hỏi thẳng. Không thêm dòng ghi công AI vào bài viết.\n");
    s
}

pub fn context_body(
    m: &Manifest,
    src: &Sources,
    purpose: &str,
    llm: &str,
    kind_label: &str,
    opened_at: &str,
) -> String {
    let mut lines = vec![
        "Bối cảnh hội thoại (OfficeLLM tự thêm vào tin nhắn đầu tiên)".to_string(),
        format!("- Mục đích: {purpose}"),
        format!("- Dự án: \"{}\" (loại {kind_label}, tệp chính {})", m.name, m.main_file()),
        "- Nguồn tin cậy: luôn đọc các nguồn đã gắn (liệt kê trong AGENTS.md, mục Nguồn tin cậy) trước khi viết hay sửa nội dung mô tả chúng. Nguồn là sự thật; chỗ nào bài viết, trí nhớ hay lịch sử hội thoại lệch với nguồn thì theo nguồn và báo cho người dùng.".to_string(),
    ];
    for t in src.present.iter().take(CONTEXT_TRUTHS) {
        lines.push(format!(
            "  · {}{}",
            t.path,
            with_desc(&t.description, " — ")
        ));
    }
    if !m.resources.is_empty() {
        lines.push(format!(
            "- Tài nguyên: {} mục (ảnh trong resources/, link), xem AGENTS.md.",
            m.resources.len()
        ));
    }
    lines
        .push("- Skill viết bài trong .claude/skills/: dùng khi việc khớp mô tả của skill.".into());
    lines.push(format!("- LLM: {llm}. Mở lúc {opened_at}."));
    lines.join("\n")
}

pub fn wrap_context(body: &str) -> String {
    format!("{CONTEXT_OPEN}\n{body}\n{CONTEXT_CLOSE}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::project::{Resource, Truth};

    #[test]
    fn agents_md_lists_sources() {
        let mut m = Manifest {
            name: "Bài".into(),
            ..Default::default()
        };
        m.truth.push(Truth {
            path: "/code".into(),
            kind: EntryKind::Folder,
            description: "mã nguồn".into(),
            ..Default::default()
        });
        m.resources.push(Resource {
            kind: ResourceKind::Link,
            url: "https://x".into(),
            title: "X".into(),
            ..Default::default()
        });
        let src = Sources {
            present: m.truth.iter().collect(),
            missing: vec![],
            maps: HashMap::new(),
            texts: HashMap::new(),
            code: HashMap::new(),
            search: None,
        };
        let s = agents_md(
            &m,
            "Viết bằng LaTeX.",
            &["academic-prose".into()],
            &src,
            &HashMap::new(),
        );
        for want in [
            "# Bài",
            "Viết bằng LaTeX.",
            "`/code` (thư mục): mã nguồn",
            "[link] X — https://x",
            "- `academic-prose`",
        ] {
            assert!(s.contains(want), "thiếu {want:?}");
        }
    }

    #[test]
    fn context_mentions_purpose_and_kind() {
        let m = Manifest {
            name: "A".into(),
            ..Default::default()
        };
        let src = Sources {
            present: vec![],
            missing: vec![],
            maps: HashMap::new(),
            texts: HashMap::new(),
            code: HashMap::new(),
            search: None,
        };
        let b = context_body(
            &m,
            &src,
            "viết chương 2",
            "claude",
            "Docs, LaTeX",
            "2026-12-04 10:00",
        );
        assert!(b.contains("Mục đích: viết chương 2") && b.contains("loại Docs, LaTeX"));
        assert!(wrap_context(&b).starts_with(CONTEXT_OPEN));
    }

    fn truth(path: &str, desc: &str) -> Truth {
        Truth {
            path: path.into(),
            kind: EntryKind::Folder,
            description: desc.into(),
            ..Default::default()
        }
    }

    fn seen(path: &str, desc: &str) -> SeenTruth {
        SeenTruth {
            path: path.into(),
            description: desc.into(),
        }
    }

    #[test]
    fn changes_cover_added_removed_missing_and_edited() {
        let kept = truth("/a", "mới");
        let added = truth("/b", "số liệu");
        let gone = truth("/d", "");
        let src = Sources {
            present: vec![&kept, &added],
            missing: vec![&gone],
            maps: HashMap::new(),
            texts: HashMap::new(),
            code: HashMap::new(),
            search: None,
        };
        let before = [seen("/a", "cũ"), seen("/c", ""), seen("/d", "")];
        let note = truth_changes(&before, &src).unwrap();
        for want in [
            "Gắn thêm: /b — số liệu",
            "Đổi mô tả: /a — mới",
            "Đã gỡ, đừng dựa vào nữa: /c",
            "Không còn trên máy, bỏ qua: /d",
        ] {
            assert!(note.contains(want), "thiếu {want:?} trong {note}");
        }
        assert!(truth_changes(&src.seen(), &src).is_none());
    }

    #[test]
    fn agents_md_maps_folders_and_skips_missing() {
        let m = Manifest {
            name: "B".into(),
            ..Default::default()
        };
        let code = truth("/code", "");
        let gone = truth("/gone", "");
        let node = |name: &str, depth, files, key: &[&str]| MapNode {
            name: name.into(),
            depth,
            files,
            key: key.iter().map(|k| k.to_string()).collect(),
        };
        let mut nodes = vec![
            node("", 0, 9, &["README.md"]),
            node("src", 1, 7, &["go.mod"]),
            node("api", 2, 3, &[]),
        ];
        nodes.extend((0..50).map(|i| node(&format!("d{i}"), 2, 0, &[])));
        let mut maps = HashMap::new();
        maps.insert(
            "/code".to_string(),
            FolderMap {
                nodes,
                truncated: false,
            },
        );
        let src = Sources {
            present: vec![&code],
            missing: vec![&gone],
            maps,
            texts: HashMap::new(),
            code: HashMap::new(),
            search: None,
        };
        let s = agents_md(&m, "", &[], &src, &HashMap::new());
        assert!(s.contains("Sơ đồ: 9 tệp; đọc trước: `README.md`"), "{s}");
        assert!(s.contains("  - `src/` 7 tệp · `go.mod`"), "{s}");
        assert!(!s.contains("`api/`"), "{s}");
        assert!(s.contains("còn 51 thư mục con"), "{s}");
        assert!(s.contains("1 nguồn đã gắn không còn trên máy nên bị bỏ qua: `/gone`"));
        assert!(!s.contains("- `/gone`"));
    }

    #[test]
    fn agents_md_points_documents_at_text_copies() {
        let m = Manifest {
            name: "C".into(),
            ..Default::default()
        };
        let pdf = Truth {
            path: "/r/report.pdf".into(),
            kind: EntryKind::File,
            ..Default::default()
        };
        let folder = truth("/docs", "");
        let copy = |source: &str, status, file: &str, pages| TextCopy {
            source: source.into(),
            file: file.into(),
            pages,
            status,
            ..Default::default()
        };
        let mut texts = HashMap::new();
        texts.insert(
            "/r/report.pdf".to_string(),
            vec![copy(
                "/r/report.pdf",
                TextStatus::Ready,
                ".officellm/truth-text/report-ab.md",
                52,
            )],
        );
        texts.insert(
            "/docs".to_string(),
            vec![
                copy("/docs/a/scan.pdf", TextStatus::NoText, "", 3),
                copy("/docs/b.docx", TextStatus::Pending, "", 0),
            ],
        );
        let src = Sources {
            present: vec![&pdf, &folder],
            missing: vec![],
            maps: HashMap::new(),
            texts,
            code: HashMap::new(),
            search: None,
        };
        let s = agents_md(&m, "", &[], &src, &HashMap::new());
        for want in [
            "  Đọc: bản chữ `.officellm/truth-text/report-ab.md` (52 trang)",
            "Tài liệu PDF/DOCX: 2 tệp, 0 có bản chữ",
            "    - `a/scan.pdf` → PDF ảnh, không có lớp chữ",
            "    - `b.docx` → bản chữ đang được tạo",
            "`## Trang N`",
        ] {
            assert!(s.contains(want), "thiếu {want:?} trong\n{s}");
        }
    }

    #[test]
    fn agents_md_describes_linked_project() {
        let m = Manifest {
            name: "Slide".into(),
            ..Default::default()
        };
        let docs = Truth {
            path: "/do-an".into(),
            kind: EntryKind::Project,
            ..Default::default()
        };
        let src = Sources {
            present: vec![&docs],
            missing: vec![],
            maps: HashMap::new(),
            texts: HashMap::new(),
            code: HashMap::new(),
            search: None,
        };
        let mut links = HashMap::new();
        links.insert("/do-an".to_string(), "  Dự án \"Đồ án\"\n".to_string());
        let s = agents_md(&m, "", &[], &src, &links);
        assert!(
            s.contains("- `/do-an` (dự án OfficeLLM)\n  Dự án \"Đồ án\""),
            "{s}"
        );
    }
}
