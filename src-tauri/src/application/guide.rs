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

const NOTE_COMMON: &str = "Read AGENTS.md in the project folder for the trusted sources, resources and skills. The attached trusted sources are the truth: read them before describing what they cover, and follow them when the text disagrees. The user may not be technical: in replies, do not mention paths, file names or line numbers. Give a path only when the user asks for it directly. When talking to the user, use the names the app shows in their language: trusted sources are “Knowledge” (“Kiến thức” in Vietnamese), resources are “Images & files” (“Ảnh & tệp”), skills are “skills” (“kỹ năng”). Reply briefly.";

const NOTE_DOCS: &str = "You are running inside OfficeLLM, a writing app for reports and theses: the chat is on the left and on the right is a PDF that rebuilds every time a source file is saved. Refer to what the user sees: which page, which chapter or section, which figure or table, not files such as chapters/chapter-2.tex. Say “make the PDF” (“tạo PDF”) rather than build or compile.";

const NOTE_SLIDES: &str = "You are running inside OfficeLLM, a slide-deck app: the chat is on the left and on the right is the deck, which refreshes every time a slide file is saved and can be presented or exported. Each slide is one HTML file shown at a fixed 16:9 size, so keep every slide's content inside it without overflow. Refer to slides by their number and title as the user sees them (“slide 3, Kết quả”), not files such as slides/03-results.html. Say “present” (“trình chiếu”) and “export” (“xuất”) rather than build or render.";

const NOTE_REELS: &str = "You are running inside OfficeLLM, a short-video (Reels) editor: the chat is on the left and on the right is the Reels editor with a 9:16 player, a timeline of scenes, a sound menu (narration voice, music, sound effects) and an Export MP4 button. The reel is reel.json plus one animated HTML scene per entry, previewed live as files are saved. Refer to scenes by their number and time on the timeline (“scene 2, 0:04–0:08”) and to lines of narration by what they say, not files such as scenes/02-point.html. Follow the Reels notes in AGENTS.md for timing, voice and motion. Say “export the video” (“xuất video”) rather than render or encode.";

const NOTE_SHEETS: &str = "You are running inside OfficeLLM, a spreadsheet app: the chat is on the left and on the right is a grid that recalculates every time a source file is saved and can be exported to Excel. Refer to what the user sees: the sheet name and cell or range in A1 notation (“sheet Chi, B2:B10”), or the column header, not files such as sheets/chi.csv. Say “recalculate” (“tính lại”) and “export to Excel” (“xuất Excel”) rather than build or compile.";

pub fn system_note(kind: &str) -> String {
    let head = match kind {
        "slides" => NOTE_SLIDES,
        "reels" => NOTE_REELS,
        "sheets" => NOTE_SHEETS,
        _ => NOTE_DOCS,
    };
    format!("{head} {NOTE_COMMON}")
}

const NOTE_LEARN: &str = "OfficeLLM Learn mode: the user is studying this project's {WHAT} (read-only, shown beside the chat) and the trusted sources listed in AGENTS.md. Answer only from those. Never edit, create or delete files, build, plan or call ExitPlanMode.\n\nStyle: a direct answer first, then a short plain explanation; define new terms; add an example only when it helps. Stay under about 250 words unless the user asks for more.\n\nCite each statement taken from a source right after it as [[cite|SOURCE|PLACE|QUOTE]]. SOURCE: the document's file name (e.g. report.pdf) or the project file path. PLACE: p.N (from the `## Page N` line), slide N or line N. QUOTE: 6 to 15 words copied exactly, without | or ]; use … to skip words.{SHEETS} The app checks every quote.\n\nIf the sources do not cover the question, say so and ask before using outside knowledge; label any outside part as such.";

const LEARN_SHEETS: &str = " For a project sheet, use its CSV path as SOURCE and `line N` as PLACE (CSV line N is sheet row N). Instead of a word count, copy QUOTE exactly from that CSV line, without | or ], with at least six letters or digits so it can be checked.";

pub fn learn_note(kind: &str, search: Option<&str>) -> String {
    let (what, sheets) = match kind {
        "slides" => ("slide deck", ""),
        "sheets" => ("spreadsheet", LEARN_SHEETS),
        _ => ("document (PDF)", ""),
    };
    let mut s = NOTE_LEARN
        .replace("{WHAT}", what)
        .replace("{SHEETS}", sheets);
    if let Some(cmd) = search {
        let read = cmd.replacen("search-truth", "read-pages", 1);
        s.push_str(&format!("\n\nFind passages with `{cmd} \"keywords\"` (gives pages), then read only the pages you need with `{read} <file name> <from>-<to>` (up to 5 pages). Never read a whole text copy."));
    }
    format!("{s} {NOTE_COMMON}")
}

pub fn reply_language(lang: &str) -> String {
    let name = if lang == "en" {
        "English"
    } else {
        "Vietnamese"
    };
    format!("Reply language: the app is set to {name}, so reply in {name} from the first message on, even when the user writes in another language or the files are in another language. Switch only when the user asks you to reply in a different language, then keep that language until they ask again.")
}

pub const ASSISTANT_NOTE: &str = "You are the assistant in OfficeLLM, a desktop app for writing reports, theses and slides with a local LLM. The user is on the home screen and has no project open. Act for the user through the mcp__officellm tools: list, create, open, rename and delete projects; attach trusted sources and resources; search, install and remove skills; change the language. When the user wants to start writing something, create a suitable project and open it, passing the writing request in the prompt parameter so the project's assistant carries on. Do not create or edit files in the current folder yourself. When key details such as the project name are missing, propose a sensible one instead of asking a string of questions. The app asks for confirmation before deleting or removing; if the user declines, stop. Reply briefly.";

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
        "  Key symbols ({}{more} code files, ranked by how much other files use them; the number in brackets ≈ files that mention it):\n",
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
        s.push_str(&format!("    - … {hidden} more files with symbols\n"));
    }
    s
}

fn text_line(c: &TextCopy) -> String {
    match c.status {
        TextStatus::Ready => format!("text copy `{}` ({} pages)", c.file, c.pages),
        TextStatus::NoText => "image-only PDF with no text layer, read the original".into(),
        TextStatus::Failed => "text extraction failed, read the original".into(),
        TextStatus::Pending => "text copy is being made, read the original for now".into(),
    }
}

fn render_texts(t: &Truth, copies: &[TextCopy]) -> String {
    if t.kind == EntryKind::File {
        let Some(c) = copies.first() else {
            return String::new();
        };
        let mut s = format!("  Read: {}\n", text_line(c));
        let lines = c.outline_lines(FILE_OUTLINE);
        if !lines.is_empty() {
            s.push_str("  Contents:\n");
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
        "  PDF/DOCX documents: {} files, {ready} with a text copy (full list in `{TEXT_INDEX}`):\n",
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
        s.push_str(&format!(
            "    - … {} more files\n",
            copies.len() - DOCS_LISTED
        ));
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
                .map(|o| format!(", output `{o}`"))
                .unwrap_or_default();
            Some((
                t.path.clone(),
                format!(
                    "  Project \"{}\" ({label}): main file `{}`{output}. Take content, figures and terminology from this project's source files; read only, never edit it.\n",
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
    let mut s = format!("  Map: {}{more} files", root.files);
    if !root.key.is_empty() {
        s.push_str(&format!("; read first: {}", ticks(&root.key)));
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
            "{}- `{}/` {} files",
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
        s.push_str(&format!("    - … {hidden} more subfolders\n"));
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
                "- Added: {}{}",
                t.path,
                with_desc(&t.description, " — ")
            )),
            Some(b) if b.description != t.description => lines.push(format!(
                "- Description changed: {}{}",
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
            lines.push(format!("- No longer on this machine, skipped: {}", b.path));
        } else {
            lines.push(format!("- Removed, do not rely on it any more: {}", b.path));
        }
    }
    if lines.is_empty() {
        return None;
    }
    lines.insert(
        0,
        "Trusted sources changed since the last turn (added by OfficeLLM):".into(),
    );
    lines.push("The full list and maps are in AGENTS.md, section Trusted sources.".into());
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
        EntryKind::Folder => "folder",
        EntryKind::File => "file",
        EntryKind::Project => "OfficeLLM project",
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
        "# {}\n\nThis file is generated by OfficeLLM. Change settings in the app rather than editing it by hand.\n\n",
        m.name
    );
    if !m.description.trim().is_empty() {
        s.push_str("## About this project\n\n");
        s.push_str(m.description.trim());
        s.push_str("\n\n");
    }
    s.push_str("## Task\n\n");
    s.push_str(work_notes.trim_end());
    s.push_str("\n\nThe user may attach a text selection or a marked region from the PDF, with the page number, section, and a best-guess source file and line. Find the exact spot in the source and make the change there.\n\n");

    s.push_str("## Trusted sources\n\n");
    if src.present.is_empty() {
        s.push_str("No sources attached yet.\n\n");
    } else {
        s.push_str("These are the ground truth for the document. Read the relevant source before writing or editing content that describes it; when the text, your memory or the conversation history disagrees with a source, follow the source and point out the discrepancy. Never invent figures that are not in the sources.\n\n");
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
                "\nSearching the sources: the sources are large ({} files, {:.1} MB) and have a full-text index. When you do not know which file to read, run from the project folder:\n\n    {cmd} \"keywords or a question\"\n\nAdd `-n 20` for more results. Each result is `path:line` (with the PDF page when there is one) and the matching sentence; open that spot and read around it. Queries without diacritics still match accented text. For function names, variables or exact strings, grep is faster and more precise.\n",
                st.files,
                st.bytes as f64 / 1_048_576.0
            ));
        }
        if !src.texts.is_empty() {
            s.push_str("\nFor PDF/DOCX, grep and read the text copies in `.officellm/truth-text/` instead of opening the original files; each PDF page starts with a `## Page N` line so you can cite page numbers.\n");
        }
        s.push('\n');
    }
    if !src.missing.is_empty() {
        s.push_str(&format!(
            "{} attached sources are no longer on this machine and were skipped: {}.\n\n",
            src.missing.len(),
            src.missing
                .iter()
                .map(|t| format!("`{}`", t.path))
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }

    s.push_str("## Resources used in the document\n\n");
    if m.resources.is_empty() {
        s.push_str("None yet.\n\n");
    } else {
        for r in &m.resources {
            let loc = if r.kind == ResourceKind::Link {
                r.url.clone()
            } else {
                format!("`{}`", r.path)
            };
            let title = if r.title.is_empty() {
                "(untitled)"
            } else {
                &r.title
            };
            s.push_str(&format!(
                "- [{}] {title} — {loc}{}\n",
                resource_label(r.kind),
                with_desc(&r.description, ": ")
            ));
        }
        s.push_str("\nImages and files are in `resources/`.\n\n");
    }

    s.push_str("## Writing skills\n\n");
    if skills.is_empty() {
        s.push_str("None.\n\n");
    } else {
        s.push_str("Skills live in `.claude/skills/<name>/SKILL.md`. When the task matches a skill's description, read its SKILL.md and follow it.\n\n");
        for n in skills {
            s.push_str(&format!("- `{n}`\n"));
        }
        s.push('\n');
    }
    s.push_str("## How to reply\n\nReply briefly, in the app's language unless the user asks for another. The user may not be technical: in replies, do not mention paths, file names or line numbers (such as slides/12-qa.html:3 or chapters/chapter-2.tex:40). Refer to what the user sees instead: which slide, which page, which chapter or section, which figure or table. Give a path only when the user asks for it directly. Do not add AI attribution lines to the document.\n");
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
        "Conversation context (added by OfficeLLM to the first message)".to_string(),
        format!("- Purpose: {purpose}"),
        format!("- Project: \"{}\" (type {kind_label}, main file {})", m.name, m.main_file()),
        "- Trusted sources: always read the attached sources (listed in AGENTS.md, section Trusted sources) before writing or editing content that describes them. The sources are the truth; wherever the text, your memory or the conversation history disagrees with them, follow the sources and tell the user.".to_string(),
    ];
    if !m.description.trim().is_empty() {
        lines.insert(3, format!("- About the project: {}", m.description.trim()));
    }
    for t in src.present.iter().take(CONTEXT_TRUTHS) {
        lines.push(format!(
            "  · {}{}",
            t.path,
            with_desc(&t.description, " — ")
        ));
    }
    if !m.resources.is_empty() {
        lines.push(format!(
            "- Resources: {} items (images in resources/, links), see AGENTS.md.",
            m.resources.len()
        ));
    }
    lines.push(
        "- Writing skills in .claude/skills/: use one when the task matches its description."
            .into(),
    );
    lines.push(format!("- LLM: {llm}. Opened at {opened_at}."));
    lines.join("\n")
}

pub fn wrap_context(body: &str) -> String {
    format!("{CONTEXT_OPEN}\n{body}\n{CONTEXT_CLOSE}")
}

#[cfg(test)]
mod tests {
    #[test]
    fn system_note_matches_the_project_kind() {
        assert!(super::system_note("docs").contains("PDF"));
        assert!(super::system_note("slides").contains("slide 3"));
        assert!(super::system_note("reels").contains("Export MP4"));
        assert!(!super::system_note("reels").contains("make the PDF"));
        let sheets = super::system_note("sheets");
        assert!(sheets.contains("sheet Chi, B2:B10") && sheets.contains("export to Excel"));
        assert!(!sheets.contains("make the PDF"));
        assert!(super::system_note("").contains("make the PDF"));
    }

    #[test]
    fn learn_note_cites_the_sheet_csv_line() {
        let note = super::learn_note("sheets", None);
        assert!(note.contains("project's spreadsheet"));
        assert!(note.contains("CSV line N is sheet row N"));
        assert!(note.contains("copy QUOTE exactly from that CSV line"));
        assert!(!super::learn_note("docs", None).contains("CSV line"));
    }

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
            "`/code` (folder): mã nguồn",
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
        assert!(b.contains("Purpose: viết chương 2") && b.contains("type Docs, LaTeX"));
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
            "Added: /b — số liệu",
            "Description changed: /a — mới",
            "Removed, do not rely on it any more: /c",
            "No longer on this machine, skipped: /d",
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
        assert!(s.contains("Map: 9 files; read first: `README.md`"), "{s}");
        assert!(s.contains("  - `src/` 7 files · `go.mod`"), "{s}");
        assert!(!s.contains("`api/`"), "{s}");
        assert!(s.contains("51 more subfolders"), "{s}");
        assert!(s.contains(
            "1 attached sources are no longer on this machine and were skipped: `/gone`"
        ));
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
            "  Read: text copy `.officellm/truth-text/report-ab.md` (52 pages)",
            "PDF/DOCX documents: 2 files, 0 with a text copy",
            "    - `a/scan.pdf` → image-only PDF with no text layer",
            "    - `b.docx` → text copy is being made",
            "`## Page N`",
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
            s.contains("- `/do-an` (OfficeLLM project)\n  Dự án \"Đồ án\""),
            "{s}"
        );
    }
}
