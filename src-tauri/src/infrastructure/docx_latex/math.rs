use super::xml::El;

pub struct MathOut {
    pub tex: String,
    pub unsure: bool,
}

pub fn omml(e: &El) -> MathOut {
    let mut m = Math { unsure: false };
    let tex = m.node(e).trim().to_string();
    MathOut {
        tex: tidy(&tex),
        unsure: m.unsure,
    }
}

struct Math {
    unsure: bool,
}

fn tidy(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut last_space = false;
    for c in s.chars() {
        if c.is_whitespace() {
            if !last_space {
                out.push(' ');
            }
            last_space = true;
        } else {
            out.push(c);
            last_space = false;
        }
    }
    out.trim().to_string()
}

fn symbol(c: char) -> Option<&'static str> {
    Some(match c {
        'α' => "\\alpha ",
        'β' => "\\beta ",
        'γ' => "\\gamma ",
        'δ' => "\\delta ",
        'ε' => "\\varepsilon ",
        'ϵ' => "\\epsilon ",
        'ζ' => "\\zeta ",
        'η' => "\\eta ",
        'θ' => "\\theta ",
        'ϑ' => "\\vartheta ",
        'ι' => "\\iota ",
        'κ' => "\\kappa ",
        'λ' => "\\lambda ",
        'μ' => "\\mu ",
        'ν' => "\\nu ",
        'ξ' => "\\xi ",
        'π' => "\\pi ",
        'ρ' => "\\rho ",
        'σ' => "\\sigma ",
        'ς' => "\\varsigma ",
        'τ' => "\\tau ",
        'υ' => "\\upsilon ",
        'φ' => "\\varphi ",
        'ϕ' => "\\phi ",
        'χ' => "\\chi ",
        'ψ' => "\\psi ",
        'ω' => "\\omega ",
        'Γ' => "\\Gamma ",
        'Δ' => "\\Delta ",
        'Θ' => "\\Theta ",
        'Λ' => "\\Lambda ",
        'Ξ' => "\\Xi ",
        'Π' => "\\Pi ",
        'Σ' => "\\Sigma ",
        'Υ' => "\\Upsilon ",
        'Φ' => "\\Phi ",
        'Ψ' => "\\Psi ",
        'Ω' => "\\Omega ",
        '≤' => "\\le ",
        '≥' => "\\ge ",
        '≠' => "\\neq ",
        '≈' => "\\approx ",
        '≡' => "\\equiv ",
        '∼' => "\\sim ",
        '≅' => "\\cong ",
        '×' => "\\times ",
        '·' => "\\cdot ",
        '⋅' => "\\cdot ",
        '÷' => "\\div ",
        '±' => "\\pm ",
        '∓' => "\\mp ",
        '∗' => "\\ast ",
        '→' => "\\to ",
        '←' => "\\leftarrow ",
        '↔' => "\\leftrightarrow ",
        '⇒' => "\\Rightarrow ",
        '⇐' => "\\Leftarrow ",
        '⇔' => "\\Leftrightarrow ",
        '↦' => "\\mapsto ",
        '∞' => "\\infty ",
        '∈' => "\\in ",
        '∉' => "\\notin ",
        '∋' => "\\ni ",
        '⊂' => "\\subset ",
        '⊆' => "\\subseteq ",
        '⊃' => "\\supset ",
        '⊇' => "\\supseteq ",
        '∪' => "\\cup ",
        '∩' => "\\cap ",
        '∅' => "\\emptyset ",
        '∀' => "\\forall ",
        '∃' => "\\exists ",
        '¬' => "\\neg ",
        '∧' => "\\wedge ",
        '∨' => "\\vee ",
        '∂' => "\\partial ",
        '∇' => "\\nabla ",
        '∑' => "\\sum ",
        '∏' => "\\prod ",
        '∫' => "\\int ",
        '∮' => "\\oint ",
        '√' => "\\surd ",
        '∝' => "\\propto ",
        '∠' => "\\angle ",
        '°' => "^{\\circ}",
        '′' => "'",
        '″' => "''",
        '…' => "\\ldots ",
        '⋯' => "\\cdots ",
        '⋮' => "\\vdots ",
        '⋱' => "\\ddots ",
        'ℝ' => "\\mathbb{R}",
        'ℕ' => "\\mathbb{N}",
        'ℤ' => "\\mathbb{Z}",
        'ℚ' => "\\mathbb{Q}",
        'ℂ' => "\\mathbb{C}",
        '⊕' => "\\oplus ",
        '⊗' => "\\otimes ",
        '∘' => "\\circ ",
        '⟨' => "\\langle ",
        '⟩' => "\\rangle ",
        '‖' => "\\|",
        '−' => "-",
        '∣' => "\\mid ",
        '⌊' => "\\lfloor ",
        '⌋' => "\\rfloor ",
        '⌈' => "\\lceil ",
        '⌉' => "\\rceil ",
        '{' => "\\{",
        '}' => "\\}",
        '%' => "\\%",
        '#' => "\\#",
        '&' => "\\&",
        '_' => "\\_",
        '$' => "\\$",
        '\\' => "\\backslash ",
        '\u{a0}' => " ",
        _ => return None,
    })
}

fn letters(t: &str) -> String {
    let mut s = String::new();
    for c in t.chars() {
        match symbol(c) {
            Some(x) => s.push_str(x),
            None => s.push(c),
        }
    }
    s
}

fn delim(c: &str) -> String {
    match c {
        "" => ".".into(),
        "{" => "\\{".into(),
        "}" => "\\}".into(),
        "|" => "|".into(),
        "‖" => "\\|".into(),
        "⟨" | "〈" => "\\langle ".into(),
        "⟩" | "〉" => "\\rangle ".into(),
        "⌊" => "\\lfloor ".into(),
        "⌋" => "\\rfloor ".into(),
        "⌈" => "\\lceil ".into(),
        "⌉" => "\\rceil ".into(),
        "[" | "]" | "(" | ")" | "/" => c.into(),
        other => letters(other),
    }
}

const FUNCS: [&str; 22] = [
    "sin", "cos", "tan", "cot", "sec", "csc", "arcsin", "arccos", "arctan", "sinh", "cosh", "tanh",
    "log", "ln", "lg", "exp", "lim", "max", "min", "sup", "inf", "det",
];

impl Math {
    fn kids(&mut self, e: &El) -> String {
        e.els().map(|k| self.node(k)).collect()
    }

    fn part(&mut self, e: &El, name: &str) -> String {
        e.child(name).map(|c| self.kids(c)).unwrap_or_default()
    }

    fn group(s: String) -> String {
        format!("{{{}}}", s.trim())
    }

    fn prop<'a>(e: &'a El, pr: &str, name: &str) -> Option<&'a str> {
        e.child(pr).and_then(|p| p.val(name))
    }

    fn node(&mut self, e: &El) -> String {
        match e.name.as_str() {
            "m:oMathPara" => {
                let rows: Vec<String> = e
                    .children("m:oMath")
                    .map(|m| self.kids(m).trim().to_string())
                    .collect();
                rows.join(" \\\\ ")
            }
            "m:oMath" | "m:e" | "m:num" | "m:den" | "m:sub" | "m:sup" | "m:deg" | "m:lim"
            | "m:fName" | "m:box" | "m:borderBox" | "m:phant" | "w:ins" => self.kids(e),
            "m:r" => {
                let t = e.child("m:t").map(|t| t.text()).unwrap_or_default();
                let plain = e
                    .child("m:rPr")
                    .is_some_and(|p| p.child("m:nor").is_some() || p.val("m:sty") == Some("p"));
                let word = t.chars().filter(|c| c.is_alphabetic()).count() > 1
                    && t.chars().all(|c| c.is_alphabetic() || c == ' ');
                if word && FUNCS.contains(&t.trim()) {
                    format!("\\{} ", t.trim())
                } else if plain && word {
                    format!("\\mathrm{{{}}}", letters(&t))
                } else if t
                    .chars()
                    .any(|c| c.is_alphabetic() && !c.is_ascii() && symbol(c).is_none())
                {
                    format!("\\text{{{}}}", t)
                } else {
                    letters(&t)
                }
            }
            "m:f" => {
                let num = self.part(e, "m:num");
                let den = self.part(e, "m:den");
                match Self::prop(e, "m:fPr", "m:type") {
                    Some("lin") => format!("{}/{}", Self::group(num), Self::group(den)),
                    Some("noBar") => format!(
                        "\\genfrac{{}}{{}}{{0pt}}{{}}{}{}",
                        Self::group(num),
                        Self::group(den)
                    ),
                    _ => format!("\\frac{}{}", Self::group(num), Self::group(den)),
                }
            }
            "m:sSup" => format!(
                "{}^{}",
                Self::group(self.part(e, "m:e")),
                Self::group(self.part(e, "m:sup"))
            ),
            "m:sSub" => format!(
                "{}_{}",
                Self::group(self.part(e, "m:e")),
                Self::group(self.part(e, "m:sub"))
            ),
            "m:sSubSup" => format!(
                "{}_{}^{}",
                Self::group(self.part(e, "m:e")),
                Self::group(self.part(e, "m:sub")),
                Self::group(self.part(e, "m:sup"))
            ),
            "m:sPre" => format!(
                "{{}}_{}^{}{}",
                Self::group(self.part(e, "m:sub")),
                Self::group(self.part(e, "m:sup")),
                Self::group(self.part(e, "m:e"))
            ),
            "m:rad" => {
                let deg = self.part(e, "m:deg");
                let hide = e.child("m:radPr").is_some_and(|p| p.flag("m:degHide"));
                let body = Self::group(self.part(e, "m:e"));
                if hide || deg.trim().is_empty() {
                    format!("\\sqrt{body}")
                } else {
                    format!("\\sqrt[{}]{body}", deg.trim())
                }
            }
            "m:d" => {
                let pr = e.child("m:dPr");
                let beg = pr.and_then(|p| p.val("m:begChr")).unwrap_or("(");
                let end = pr.and_then(|p| p.val("m:endChr")).unwrap_or(")");
                let sep = pr.and_then(|p| p.val("m:sepChr")).unwrap_or("|");
                let parts: Vec<String> = e.children("m:e").map(|c| self.kids(c)).collect();
                format!(
                    "\\left{} {} \\right{}",
                    delim(beg),
                    parts.join(&letters(sep)),
                    delim(end)
                )
            }
            "m:nary" => {
                let pr = e.child("m:naryPr");
                let chr = pr.and_then(|p| p.val("m:chr")).unwrap_or("∫");
                let op = match chr {
                    "∑" => "\\sum",
                    "∏" => "\\prod",
                    "∐" => "\\coprod",
                    "∫" => "\\int",
                    "∬" => "\\iint",
                    "∭" => "\\iiint",
                    "∮" => "\\oint",
                    "⋃" => "\\bigcup",
                    "⋂" => "\\bigcap",
                    "⋁" => "\\bigvee",
                    "⋀" => "\\bigwedge",
                    _ => {
                        self.unsure = true;
                        "\\int"
                    }
                };
                let sub = self.part(e, "m:sub");
                let sup = self.part(e, "m:sup");
                let mut s = op.to_string();
                if !sub.trim().is_empty() && !pr.is_some_and(|p| p.flag("m:subHide")) {
                    s.push_str(&format!("_{}", Self::group(sub)));
                }
                if !sup.trim().is_empty() && !pr.is_some_and(|p| p.flag("m:supHide")) {
                    s.push_str(&format!("^{}", Self::group(sup)));
                }
                format!("{s} {}", self.part(e, "m:e"))
            }
            "m:func" => {
                let name = self.part(e, "m:fName");
                let plain = name
                    .trim()
                    .trim_start_matches("\\mathrm{")
                    .trim_end_matches('}')
                    .trim()
                    .to_string();
                let head = if name.trim_start().starts_with('\\') && !name.contains("mathrm") {
                    name.trim().to_string()
                } else if FUNCS.contains(&plain.as_str()) {
                    format!("\\{plain}")
                } else {
                    format!("\\operatorname{{{plain}}}")
                };
                format!("{head} {}", self.part(e, "m:e"))
            }
            "m:limLow" => format!(
                "{}_{}",
                self.part(e, "m:e").trim(),
                Self::group(self.part(e, "m:lim"))
            ),
            "m:limUpp" => format!(
                "\\overset{}{}",
                Self::group(self.part(e, "m:lim")),
                Self::group(self.part(e, "m:e"))
            ),
            "m:acc" => {
                let chr = Self::prop(e, "m:accPr", "m:chr").unwrap_or("\u{302}");
                let cmd = match chr {
                    "\u{302}" | "^" => "\\hat",
                    "\u{303}" | "~" => "\\tilde",
                    "\u{304}" | "\u{305}" | "¯" => "\\bar",
                    "\u{20d7}" | "→" => "\\vec",
                    "\u{307}" => "\\dot",
                    "\u{308}" => "\\ddot",
                    "\u{306}" => "\\breve",
                    "\u{30c}" => "\\check",
                    _ => {
                        self.unsure = true;
                        "\\hat"
                    }
                };
                format!("{cmd}{}", Self::group(self.part(e, "m:e")))
            }
            "m:bar" => {
                let top = Self::prop(e, "m:barPr", "m:pos") == Some("top");
                format!(
                    "{}{}",
                    if top { "\\overline" } else { "\\underline" },
                    Self::group(self.part(e, "m:e"))
                )
            }
            "m:groupChr" => {
                let top = Self::prop(e, "m:groupChrPr", "m:pos") == Some("top");
                format!(
                    "{}{}",
                    if top { "\\overbrace" } else { "\\underbrace" },
                    Self::group(self.part(e, "m:e"))
                )
            }
            "m:m" => {
                let rows: Vec<String> = e
                    .children("m:mr")
                    .map(|r| {
                        r.children("m:e")
                            .map(|c| self.kids(c).trim().to_string())
                            .collect::<Vec<_>>()
                            .join(" & ")
                    })
                    .collect();
                format!("\\begin{{matrix}} {} \\end{{matrix}}", rows.join(" \\\\ "))
            }
            "m:eqArr" => {
                let rows: Vec<String> = e
                    .children("m:e")
                    .map(|c| self.kids(c).trim().to_string())
                    .collect();
                format!(
                    "\\begin{{aligned}} {} \\end{{aligned}}",
                    rows.join(" \\\\ ")
                )
            }
            "m:rPr" | "m:fPr" | "m:dPr" | "m:naryPr" | "m:radPr" | "m:accPr" | "m:barPr"
            | "m:sSupPr" | "m:sSubPr" | "m:sSubSupPr" | "m:funcPr" | "m:limLowPr"
            | "m:limUppPr" | "m:mPr" | "m:eqArrPr" | "m:oMathParaPr" | "m:ctrlPr"
            | "m:groupChrPr" | "m:boxPr" | "m:borderBoxPr" | "m:phantPr" | "m:sPrePr" | "w:rPr"
            | "m:argPr" | "w:del" | "w:bookmarkStart" | "w:bookmarkEnd" => String::new(),
            "w:r" => letters(&e.find("w:t").map(|t| t.text()).unwrap_or_default()),
            _ => {
                self.unsure = true;
                self.kids(e)
            }
        }
    }
}
