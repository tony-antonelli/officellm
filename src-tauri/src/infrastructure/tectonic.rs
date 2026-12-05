use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use super::system::which;
use crate::domain::build::CompileOutput;
use crate::domain::project::Manifest;
use crate::ports::DocumentCompiler;
use crate::shared::tail;

const OUT_DIR: &str = "build";
const SOURCE_EXT: [&str; 11] = [
    "tex", "bib", "sty", "cls", "bst", "png", "jpg", "jpeg", "pdf", "eps", "svg",
];
const MAX_ERRORS: usize = 20;
const LOG_TAIL: usize = 4000;

#[derive(Default)]
pub struct TectonicCompiler;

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
        let _ = std::fs::create_dir_all(dir.join(OUT_DIR));
        let out = Command::new(bin)
            .args([
                "-X",
                "compile",
                m.main_file(),
                "--outdir",
                OUT_DIR,
                "--keep-logs",
            ])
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
}
