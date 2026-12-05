---
name: uml-vp
description: Draw UML diagrams (use case, sequence, class, activity, state, component, deployment, ERD) with PlantUML in the Visual Paradigm style and insert them into the LaTeX document as TikZ. Use whenever the user asks for a UML diagram, a sequence or use case diagram, an ERD, or to fix or restyle a diagram.
---

# UML diagrams in the Visual Paradigm style

This skill belongs to the `uml` plugin. The plugin folder is two levels above this skill's folder:

- `bin/plantuml.jar`: PlantUML
- `bin/jre/`: a Java runtime for this machine, so Java does not need to be installed (`bin/jre/bin/java`, or `bin/jre/bin/java.exe` on Windows)
- `styles/vp-style.puml`: Visual Paradigm look (sky blue `#78CCF4` boxes, thin black borders, Arial)
- `styles/vp-erd.puml`: ERD look (orange `#F4B478` tables, primary key above `--` in `<b>…</b>`, foreign keys in `<i>…</i>`)
- `tex/so-do-uml.tex`: the `\SoDoUML{name}` LaTeX macro
- `examples/`: a use case, a sequence and an ERD diagram

## Set up a project once

1. Create `hinh/uml/` in the project.
2. If the document does not define `\SoDoUML`, copy `tex/so-do-uml.tex` into the project (next to the other preamble files) and `\input` it in the preamble. It needs `fontspec` (XeLaTeX), `tikz` and `graphicx`; add whichever is missing.

## Draw a diagram

1. Write `hinh/uml/<name>.puml`, the name in lowercase ASCII joined by hyphens. Line 2 is always `!include vp-style.puml`, or `!include vp-erd.puml` for an ERD. Do not copy the style files into the project: the render command adds the plugin's `styles/` folder to PlantUML's include path. Do not set colors inside a diagram.
2. Write the labels in the document's language. Keep code identifiers as they are in the code.
3. Render: run
   `<plugin>/bin/jre/bin/java -Djava.awt.headless=true -Dplantuml.include.path=<plugin>/styles -jar <plugin>/bin/plantuml.jar -charset UTF-8 -Playout=smetana -failfast2 -tlatex:nopreamble "hinh/uml/*.puml"`
   from the project folder, or ask the user to choose **UML > Vẽ lại mọi sơ đồ** in the top bar. It writes `hinh/uml/<name>.tex` next to each source. A syntax error is reported as `Error line N`; fix that line and render again.
4. Insert it:
   ```latex
   \begin{figure}[htbp]
     \centering
     \SoDoUML{name}
     \caption{...}\label{fig:name}
   \end{figure}
   ```
5. Keep both the `.puml` and the generated `.tex`: the PDF build reads the `.tex`, and other members may not have the plugin.

## Rules

- Draw only what the document or the code actually has; read the source before drawing a system's structure or flow.
- One diagram per file, one idea per diagram. Split a diagram that does not fit the text width at a readable size.
- Layout uses PlantUML's built-in Smetana engine, so Graphviz is not needed.
- If `bin/jre` is missing (a plugin copied from another machine), ask the user to press **Tải lại cho máy này** on the plugin page instead of installing Java.
