use std::path::{Path, PathBuf};
use std::process::Stdio;

use super::system::which;
use crate::domain::build::CompileOutput;
use crate::domain::project::Manifest;
use crate::error::{AppError, AppResult};
use crate::ports::DocumentCompiler;
use crate::shared::{new_id, tail};

const OUT_DIR: &str = "build";
const SOURCE_EXT: [&str; 11] = [
    "tex", "bib", "sty", "cls", "bst", "png", "jpg", "jpeg", "pdf", "eps", "svg",
];
const MAX_ERRORS: usize = 20;
const LOG_TAIL: usize = 4000;
const TEACHER_MAIN: &str = "giao-vien.tex";

pub fn export_exam_teacher_pdf(dir: &Path, m: &Manifest, dest: &Path) -> AppResult<()> {
    if m.kind() != "docs"
        || (m.template != "de-thi" && !m.doc_types.iter().any(|d| d == "exam"))
        || m.main_file() != "main.tex"
        || !dir.join(TEACHER_MAIN).is_file()
    {
        return Err(tr!(
            "Dự án chưa có tệp giao-vien.tex cho bản đề giáo viên.",
            "The exam project needs a giao-vien.tex file for the teacher copy."
        )
        .into());
    }

    let compiler = TectonicCompiler;
    let build = dir.join(OUT_DIR);
    std::fs::create_dir_all(&build)?;
    let build = build.canonicalize()?;
    let preview = build.join("main.pdf");
    let target = dest
        .canonicalize()
        .ok()
        .or_else(|| Some(dest.parent()?.canonicalize().ok()?.join(dest.file_name()?)));
    if target
        .as_ref()
        .is_some_and(|p| p == &preview || preview.canonicalize().is_ok_and(|actual| p == &actual))
    {
        return Err(tr!(
            "Hãy lưu bản giáo viên ở một tệp riêng với bản xem trước của học sinh.",
            "Save the teacher copy to a different file from the student preview."
        )
        .into());
    }

    let staging = build.join(format!(".exam-export-{}", new_id()));
    std::fs::create_dir(&staging)?;
    let output = compiler.compile_to(dir, TEACHER_MAIN, &staging);
    let result = if output.ok {
        std::fs::copy(staging.join("giao-vien.pdf"), dest)
            .map(|_| ())
            .map_err(AppError::from)
    } else {
        Err(AppError::msg(if output.errors.is_empty() {
            output.log
        } else {
            output.errors.join("\n")
        }))
    };
    let _ = std::fs::remove_dir_all(staging);
    result
}

#[derive(Default)]
pub struct TectonicCompiler;

impl TectonicCompiler {
    fn compile_to(&self, dir: &Path, main: &str, out_dir: &Path) -> CompileOutput {
        let Some(bin) = which("tectonic") else {
            return CompileOutput {
                ok: false,
                errors: vec![tr!(
                    "Máy chưa có Tectonic, công cụ để tạo PDF. Cài trên macOS: brew install tectonic · Windows: winget install tectonic · Linux: xem tectonic-typesetting.github.io",
                    "Tectonic is not installed. macOS: brew install tectonic · Windows: winget install tectonic · Linux: see tectonic-typesetting.github.io"
                )],
                log: String::new(),
            };
        };
        let out = super::system::command(&bin)
            .args(["-X", "compile", main, "--outdir"])
            .arg(out_dir)
            .arg("--keep-logs")
            .current_dir(dir)
            .stdin(Stdio::null())
            .output();
        match out {
            Err(e) => CompileOutput {
                ok: false,
                errors: vec![e.to_string()],
                log: String::new(),
            },
            Ok(o) => {
                let text = format!(
                    "{}{}",
                    String::from_utf8_lossy(&o.stdout),
                    String::from_utf8_lossy(&o.stderr)
                );
                CompileOutput {
                    ok: o.status.success(),
                    errors: text
                        .lines()
                        .filter(|l| l.starts_with("error") || l.starts_with('!'))
                        .take(MAX_ERRORS)
                        .map(String::from)
                        .collect(),
                    log: tail(&text, LOG_TAIL),
                }
            }
        }
    }
}

impl DocumentCompiler for TectonicCompiler {
    fn kind(&self) -> &str {
        "docs"
    }

    fn label(&self) -> &str {
        "Docs, LaTeX"
    }

    fn source_extensions(&self) -> &[&str] {
        &["tex"]
    }

    fn is_source(&self, rel: &Path) -> bool {
        let first = rel
            .components()
            .next()
            .map(|c| c.as_os_str().to_string_lossy().to_string())
            .unwrap_or_default();
        if first.starts_with('.') || first == OUT_DIR || first == "node_modules" {
            return false;
        }
        let ext = rel
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        SOURCE_EXT.contains(&ext.as_str())
    }

    fn output(&self, dir: &Path, m: &Manifest) -> PathBuf {
        let stem = Path::new(m.main_file())
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "main".into());
        dir.join(OUT_DIR).join(format!("{stem}.pdf"))
    }

    fn compile(&self, dir: &Path, m: &Manifest) -> CompileOutput {
        let _ = std::fs::create_dir_all(dir.join(OUT_DIR));
        self.compile_to(dir, m.main_file(), Path::new(OUT_DIR))
    }

    fn agent_notes(&self, m: &Manifest) -> String {
        format!(
            "Write a report in LaTeX. The main file is `{main}`; OfficeLLM compiles it with Tectonic every time a source file is saved and shows the PDF next to the chat, so there is no need to compile yourself unless you want to read the error log (`{OUT_DIR}/*.log`). Insert images from `resources/` with `\\includegraphics{{resources/...}}`.",
            main = m.main_file()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_filter() {
        let c = TectonicCompiler;
        let cases = [
            ("chuong/a.tex", true),
            ("hinh/x.PNG", true),
            ("build/main.pdf", false),
            (".officellm/x.tex", false),
            ("AGENTS.md", false),
            ("officellm.json", false),
        ];
        for (p, want) in cases {
            assert_eq!(c.is_source(Path::new(p)), want, "{p}");
        }
    }

    #[test]
    fn output_follows_main() {
        let m = Manifest {
            main: "bao-cao.tex".into(),
            ..Default::default()
        };
        assert_eq!(
            TectonicCompiler.output(Path::new("/p"), &m),
            PathBuf::from("/p/build/bao-cao.pdf")
        );
    }

    #[test]
    #[ignore = "requires local Market fixture, Tectonic and pdftotext"]
    fn market_exam_exports_student_and_teacher_copies() {
        use std::{fs, process::Command, sync::Arc};

        use crate::application::{
            projects::{NewProject, ProjectService},
            registry::Compilers,
            skills::SkillService,
        };
        use crate::domain::skill::SkillScope;
        use crate::infrastructure::{
            catalog::{BundledCatalog, JsonRecentStore},
            cloud_api::HttpCloud,
            fs_skills::FsSkillStore,
            fs_store::FsProjectStore,
            market_catalog::MarketCatalog,
            packages::{HubPacker, Opened, PackageHub},
        };

        let api = std::env::var("OFFICELLM_API").expect("set OFFICELLM_API to the local Market");
        assert!(api.starts_with("http://127.0.0.1:"));
        let root = std::env::temp_dir().join(format!("oflm-exam-{}", new_id()));
        fs::create_dir_all(&root).unwrap();
        let cloud = Arc::new(HttpCloud::from_env());
        let skills = Arc::new(SkillService::new(
            Arc::new(FsSkillStore),
            cloud.clone(),
            root.join("skills-home"),
        ));
        let projects = ProjectService::new(
            Arc::new(FsProjectStore::default()),
            Arc::new(JsonRecentStore::new(root.join("recent.json"))),
            Arc::new(MarketCatalog::new(
                BundledCatalog::new(root.join("empty-bundled")),
                cloud,
                root.join("catalog"),
            )),
            Compilers::default().with(Arc::new(TectonicCompiler)),
        );
        let hub = PackageHub::new(root.join("packages"), Arc::new(|_| {}));
        projects.use_packer(Arc::new(HubPacker(hub.clone())));
        projects.use_skills(skills.clone());

        assert!(projects.doc_types().iter().any(|t| t.id == "exam"));
        assert!(projects
            .list_templates()
            .iter()
            .any(|t| t.id == "de-thi" && t.source == "market" && t.skills == ["soan-de"]));
        let market = skills.market("").unwrap();
        let skill = market.iter().find(|s| s.id == "soan-de").unwrap();
        let (_, manifest) = projects
            .create(NewProject {
                name: "Kiểm tra Toán 7".into(),
                parent: root.clone(),
                llm: "codex".into(),
                template: "de-thi".into(),
                kind: "docs".into(),
                doc_type: "exam".into(),
                description: String::new(),
            })
            .unwrap();
        assert_eq!(manifest.doc_types, ["exam"]);
        assert_eq!(manifest.main_file(), "main.tex");
        assert!(manifest.suggestions.is_empty());
        hub.close_all();
        let reopened = PackageHub::new(root.join("reopened"), Arc::new(|_| {}));
        let package = root.join("Kiểm tra Toán 7.oflm");
        let Opened::Ready { path, .. } = reopened.open(&package, false).unwrap() else {
            panic!("the saved exam package should reopen");
        };
        let dir = PathBuf::from(path);
        let manifest = projects.open(&dir).unwrap();
        let installed = skills.list(SkillScope::Project, Some(&dir)).unwrap();
        assert_eq!(installed[0].name, "soan-de");
        assert_eq!(installed[0].source.as_ref().unwrap().version, skill.version);
        assert!(dir
            .join(".claude/skills/soan-de/references/ra-de.md")
            .is_file());

        let compiler = TectonicCompiler;
        let result = compiler.compile(&dir, &manifest);
        assert!(result.ok, "{}", result.log);
        let preview = compiler.output(&dir, &manifest);
        let student = root.join("hoc-sinh.pdf");
        let teacher = root.join("giao-vien.pdf");
        projects.export_pdf(&dir, &student).unwrap();
        export_exam_teacher_pdf(&dir, &manifest, &teacher).unwrap();
        assert!(export_exam_teacher_pdf(&dir, &manifest, &preview).is_err());
        assert_eq!(
            fs::read(student.as_path()).unwrap(),
            fs::read(&preview).unwrap()
        );
        let pdf_text = |file: &Path| {
            let output = Command::new("pdftotext")
                .arg(file)
                .arg("-")
                .output()
                .unwrap();
            assert!(output.status.success());
            String::from_utf8(output.stdout).unwrap()
        };
        let student_text = pdf_text(&student);
        let teacher_text = pdf_text(&teacher);
        let questions = |text: &str| {
            let (_, questions) = text.split_once("I. Trắc nghiệm").unwrap();
            questions
                .split('\x0c')
                .next()
                .unwrap()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        };
        assert_eq!(questions(&student_text), questions(&teacher_text));
        assert!(student_text.contains("Một lớp có 40 học sinh"));
        for private in [
            "Bản giáo viên",
            "Ma trận đề minh họa",
            "Đáp án và hướng dẫn chấm",
            "tính đúng 14 học sinh",
        ] {
            assert!(!student_text.contains(private), "{private}: {student_text}");
            assert!(teacher_text.contains(private), "{private}: {teacher_text}");
        }
        println!("Exam project and exported PDFs: {}", root.display());
        reopened.close_all();
    }
}
