# OfficeLLM interface system

## Direction

A writing desk: paper, notebooks, stickers. Calm and light, never a SaaS dashboard. Colour comes from the onboarding
illustrations, and the interface stays mostly neutral so the user's document is the focus.

## Tokens and palette

- Neutral surfaces: `--bg` (white card), `--bg-2` (inset areas, card footers, empty states), `--shell` (window frame).
- Single accent: `--accent` `#1a62d6`, with `--accent-soft` for soft buttons and the active-tab background.
- Four "sticker" tones, used only for identity tiles and intro icons, never for decoration:

| Tone | Background | Foreground |
|---|---|---|
| blue | `#e8f0fe` | `#1a62d6` |
| green | `#e6f4ea` | `#1e7e45` |
| peach | `#fdece5` | `#c25a37` |
| sun | `#fdf3dc` | `#9a6a0c` |

- Status: success `#1e7e45` on `#e6f4ea`; error `var(--err)` on `#fbefed`.

## Depth and spacing

- Depth comes from rings (`box-shadow: 0 0 0 1px var(--line)`) plus a very light shadow. Cards lift on hover with
  `0 4px 14px rgba(31,35,40,.07)`. No thick borders.
- Base unit 4px. Card padding 16px, list row padding 14px/16px, gap between cards 12px.
- Radius: button 8px, small tile 9px, large tile 11px, card or list 12–14px, tag 6px.

## Icons (required)

- Every button, tab, settings row, section heading, metadata item and tag has an icon to the left of its text.
  Icon-only buttons are allowed only where space is very tight, and they need a `title`.
- Icons live in `src/shared/ui/Icons.tsx`: viewBox 16, stroke 1.4, round caps. Draw a new icon in the same style;
  don't pull in a library.
- Sizes: 11–12 in tags and metadata, 13 in `btn sm`, 14–15 in tabs and nav, 15 in settings row icon squares,
  16 in section headings, 20 in large tiles.
- Fixed meanings: `IFolder` = project, `IGlobe` = shared/global, `IStore` = Market, `ISkill` = skill,
  `ISpark` = agent, `ICpu` = LLM, `IVersion` = version, `IBox` = size or bundled, `IFiles` = file count,
  `ITag` = tag, `IVerified` = author, `IRefresh` = update or retry, `ICheck` = done, `ITrash` = remove.

## Type hierarchy

- Card title 14.5px/650 with -.005em tracking; row name 13.5px/600.
- Body and summary 12.5–13px/1.55, colour `--text-2`, `text-wrap: pretty`.
- Metadata 11.5px, colour `--muted`, `tabular-nums`.

## Component patterns

- **Tile** (`.skill-tile` + tone + `md|lg`): 34px or 42px square, tone background, 1px inset ring, icon in the middle.
  The tone is a hash of the id, so the same object keeps the same colour everywhere.
- **Segmented tabs** (`.skills-tabs`): a `--bg-2` track with 3px padding and 30px-high tabs (icon + label + count pill).
  The active tab is white with a ring and an accent-coloured icon. When narrow (container ≤ 520px), the tabs share the
  full width equally.
- **Intro** (`.skills-intro`): a 30px tone icon square, a 13px hint, and an optional ghost button on the right.
- **List** (`.skill-rows`): one ringed block with a 1px divider between rows. Row = tile, name, 2-line description,
  metadata row, then a ghost button with icon + label on the right.
- **Market card** (`.skill-card`): large tile + title + author → summary → tags → metadata → a `--bg-2` footer
  separated by a top border, holding the actions. Action buttons are `btn sm soft` (accent tint) and grow to fill the
  footer. The installed state is a green pill `✓ <scope>`.
- **Metadata** (`.skill-meta`): icon 12 + text 11.5px muted, 14px horizontal gap.
- **Settings row** (`.prefs-row`): a 30px `--bg-2` icon square, then label/hint, then the value on the right.
- **Empty state** (`.skills-empty`): a `--bg-2` block with two tilted tiles overlapping, a 14px/650 title,
  a 12.5px muted line of text, and a CTA button with an icon.
- **Loading**: skeletons with the same size as the real items (`.skeleton` shimmer, turned off under
  `prefers-reduced-motion`). Don't use a bare "Loading…" line.

## Buttons

- `primary` only for the single main action in an area (for example "Thêm agent", the empty-state CTA, Save).
- `soft` for add/install actions that repeat across a list of cards.
- `ghost` for row actions (edit, remove, restore); `danger-text` / `danger-soft` for destructive actions.
- Every button: icon + label, `:active` scales to .97, transitions only background, border and transform.

## Motion

- Hover and colour transitions 150–180ms, ease-out `cubic-bezier(.23, 1, .32, 1)`.
- Don't animate actions that repeat many times; respect `prefers-reduced-motion`.

## Full-screen surfaces: Settings and onboarding

Settings (`.st`) and onboarding (`.ob`) are full-window pages, not modals, and use a neutral zinc palette instead of
the accent. The tokens are scoped to `.st, .ob`: `--ink #18181b`, `--ink-2 #3f3f46`, `--ink-muted #71717a`,
`--ink-faint #8f8f99`, `--z-line #ececef`, `--z-line-2 #e2e2e6`, `--z-hover #f4f4f5`, `--z-selected #ededf0`,
`--z-canvas #fafafa`. Inside these surfaces `.btn.primary` is ink, not blue; blue appears only in tone tiles and the
italic emphasis of the onboarding headline.

- **Settings layout**: a 264px list column (title, search with clear, grouped nav with small uppercase group headings,
  profile button at the bottom) beside a white main area with a rounded top-left corner. The header holds icon, title,
  a scope badge (`.st-scope`: account / device / all) and a close button with an `Esc` key hint. Content is a centred
  column of at most 720px with 32px between sections.
- **Settings section**: heading and one-line description, then a card (`.st-card`) of rows (`.st-row`): min 64px,
  label and description on the left, control on the right, 1px dividers. Choices use radio rows (`.st-radio`), not
  segmented buttons. Esc first clears the search, then closes.
- **Onboarding welcome**: a split screen. Left: wordmark, a serif display headline (`"New York", ui-serif`) with an
  italic `<em>` second line, a lead paragraph, the language choice as two option cards, then `btn primary lg` and a
  faint hint. Right: a `--z-canvas` panel with a masked dot grid and four slightly tilted glimpse cards that fade in.
- **Onboarding steps**: a dark rounded rail (`#111113`, radius 18px, dot grid) with wordmark, back button and a vertical
  stepper (done = filled white dot with check, current = ringed dot), beside a 448px column: heading (22px/600 and a
  muted line), option cards (`.ob-option`, 60px, ring turns ink when selected), and a footer pinned to the bottom with
  a full-width button. Under 760px the rail and welcome panel hide and a segmented progress bar appears instead.
- Motion: entrance fade of 300–400ms, dot drift and live dots off under `prefers-reduced-motion`.
