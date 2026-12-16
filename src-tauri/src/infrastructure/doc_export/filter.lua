local file = io.open("numbers.json", "r")
local D = pandoc.json.decode(file:read("a"), false)
file:close()

local word = FORMAT == "docx"
local N = D.numbers
local names = D.names
local figures, tables, heads = 0, 0, 0
local rank = { part = 0, chapter = 1, section = 2, subsection = 3, subsubsection = 4, paragraph = 5, subparagraph = 6 }
local kinds = {
  figure = names.figure, table = names.table, chapter = names.chapter, appendix = names.appendix,
  section = names.section, subsection = names.section, subsubsection = names.section, equation = names.equation,
}

local function text(s)
  return pandoc.Str(s)
end

local function escape(s)
  return (s:gsub("&", "&amp;"):gsub("<", "&lt;"):gsub(">", "&gt;"))
end

local function latex_text(s)
  local ok, doc = pcall(pandoc.read, s, "latex")
  return ((ok and pandoc.utils.stringify(doc) or s):gsub("^%s+", ""))
end

local function styled(blocks, style)
  return pandoc.Div(blocks, pandoc.Attr("", {}, { ["custom-style"] = style }))
end

local function has_class(el, c)
  return el.classes and el.classes:includes(c)
end

local function caption_prefix(list, at, name)
  local e = N[list][at]
  if N.found then
    return e and e.number ~= "" and (name .. " " .. e.number .. D.separator .. " ") or nil
  end
  return name .. " " .. at .. D.separator .. " "
end

local function prefix_caption(caption, prefix)
  if not prefix or #caption.long == 0 then return end
  local first = caption.long[1]
  if first.t ~= "Plain" and first.t ~= "Para" then return end
  first.content:insert(1, word and pandoc.Strong({ text((prefix:gsub(" $", ""))) }) or text((prefix:gsub(" $", ""))))
  first.content:insert(2, pandoc.Space())
end

local function page_break()
  return pandoc.RawBlock("openxml", '<w:p><w:r><w:br w:type="page"/></w:r></w:p>')
end

local function list_lines(entries, depth, field)
  local out = {}
  local base = D.chapters and 1 or 2
  local rows = {}
  for _, e in ipairs(entries) do
    local r = rank[e.level]
    local lvl = field and r and (r - base) or 0
    if not field or (r and lvl < depth) then
      local label = e.number
      if label ~= "" then
        if not field then
          label = (entries == N.lof and names.figure or names.table) .. " " .. label .. D.separator
        elseif e.level == "chapter" then
          label = (label:match("^%u$") and names.appendix or names.chapter) .. " " .. label .. "."
        end
        label = label .. " "
      end
      rows[#rows + 1] = { lvl = math.max(lvl, 0), s = label .. latex_text(e.title), page = e.page }
    end
  end
  for i, r in ipairs(rows) do
    local open, close = "", ""
    if field and i == 1 then
      open = '<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> TOC \\o "1-' .. depth .. '" \\h \\z \\u </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r>'
    end
    if field and i == #rows then
      close = '<w:r><w:fldChar w:fldCharType="end"/></w:r>'
    end
    out[#out + 1] = pandoc.RawBlock("openxml", string.format(
      '<w:p><w:pPr><w:pStyle w:val="OllmContents"/><w:tabs><w:tab w:val="right" w:leader="dot" w:pos="%d"/></w:tabs><w:ind w:left="%d" w:firstLine="0"/></w:pPr>%s<w:r><w:t xml:space="preserve">%s</w:t></w:r><w:r><w:tab/></w:r><w:r><w:t>%s</w:t></w:r>%s</w:p>',
      D.tab, r.lvl * 340, open, escape(r.s), escape(r.page), close))
  end
  return out
end

local function marker(el)
  if (el.t == "Para" or el.t == "Plain") and #el.content == 1 and el.content[1].t == "Str" then
    return el.content[1].text:match("^ollm(%a+)$")
  end
end

local function contents(kind)
  if not word then return {} end
  local title, entries = names.contents, N.toc
  if kind == "figurelist" then title, entries = names.figures, N.lof end
  if kind == "tablelist" then title, entries = names.tables, N.lot end
  local out = list_lines(entries, D.depth, kind == "contents")
  if #out == 0 then return {} end
  table.insert(out, 1, styled({ pandoc.Para({ text(title) }) }, "Ollm Contents Title"))
  if D.chapters then table.insert(out, 1, page_break()) end
  return out
end

local function cell_inline(blocks)
  if #blocks < 2 then return blocks end
  local out = pandoc.Inlines({})
  for i, b in ipairs(blocks) do
    if b.t ~= "Para" and b.t ~= "Plain" then return blocks end
    if i > 1 then out:insert(pandoc.LineBreak()) end
    out:extend(b.content)
  end
  return { pandoc.Plain(out) }
end

local function each_cell(tbl, fn)
  local function rows(list)
    for _, row in ipairs(list) do
      for _, cell in ipairs(row.cells) do fn(cell) end
    end
  end
  rows(tbl.head.rows)
  for _, body in ipairs(tbl.bodies) do
    rows(body.head)
    rows(body.body)
  end
  rows(tbl.foot.rows)
end

local function flat_cell(cell)
  local nested = false
  local blocks = pandoc.Blocks({})
  for _, b in ipairs(cell.contents) do
    if b.t == "Table" and #b.caption.long == 0 then
      nested = true
      each_cell(b, function(c)
        for _, x in ipairs(c.contents) do blocks:insert(x) end
      end)
    else
      blocks:insert(b)
    end
  end
  if nested then cell.contents = cell_inline(blocks) end
  for i, b in ipairs(cell.contents) do
    if b.t == "Para" then cell.contents[i] = pandoc.Plain(b.content) end
  end
end

local function layout(div, left, widths, style)
  return div:walk({
    Table = function(t)
      t.colspecs = { { left, widths[1] }, { pandoc.AlignCenter, widths[2] } }
      t.attributes["custom-style"] = "Ollm Plain"
      each_cell(t, function(c)
        c.contents = { styled(c.contents:walk({ Plain = function(p) return pandoc.Para(p.content) end }), style) }
      end)
      return t
    end,
  })
end

local function centre(blocks)
  local out = pandoc.Blocks({})
  for _, b in ipairs(blocks) do
    if b.t == "Para" or b.t == "Plain" then
      out:insert(styled({ pandoc.Para(b.content) }, "Ollm Center"))
    elseif has_class(b, "minipage") then
      for _, x in ipairs(b.content) do
        out:insert(x.t == "Para" and styled({ x }, "Ollm Flat") or x)
      end
    else
      out:insert(b)
    end
  end
  return out
end

local function reference(el)
  local kind = el.attributes["reference-type"]
  local key = el.attributes.reference
  if not kind or not key then return nil end
  local out, missing = {}, false
  for k in key:gmatch("[^,]+") do
    local l = N.labels[k:match("^%s*(.-)%s*$")]
    if not l then
      missing = true
    elseif kind:match("page") then
      out[#out + 1] = l.page
    elseif kind == "eqref" then
      out[#out + 1] = "(" .. l.number .. ")"
    elseif kind:match("label") or kind:match("auto") or kind:match("cref") then
      out[#out + 1] = (kinds[l.kind] and kinds[l.kind] .. " " or "") .. l.number
    else
      out[#out + 1] = l.number
    end
  end
  if missing or #out == 0 then
    return word and nil or el.content
  end
  local s = table.concat(out, ", ")
  if not word then return text(s) end
  el.content = { text(s) }
  return el
end

local function cite(el)
  local parts = pandoc.Inlines({})
  local author_year = D.authoryear
  local in_text = el.citations[1] and el.citations[1].mode == "AuthorInText"
  for i, c in ipairs(el.citations) do
    local v = N.cites[c.id]
    if not v then
      if D.citeproc then return nil end
      v = { c.id }
    end
    if i > 1 then parts:insert(text(author_year and "; " or ", ")) end
    if #c.prefix > 0 then parts:extend(c.prefix); parts:insert(pandoc.Space()) end
    if author_year and v[3] then
      parts:insert(text(in_text and (v[3] .. " (" .. v[2] .. ")") or (v[3] .. ", " .. v[2])))
    else
      if in_text and v[3] then parts:insert(1, text(v[3] .. " ")) end
      parts:insert(text(v[1]))
    end
    if #c.suffix > 0 then parts:insert(text(", ")); parts:extend(c.suffix) end
  end
  if author_year and in_text then return parts end
  parts:insert(1, text(author_year and "(" or "["))
  parts:insert(text(author_year and ")" or "]"))
  return parts
end

local function header(el)
  if has_class(el, "unnumbered") or not N.found then return el end
  local level = D.chapters and el.level or el.level + 1
  for i = heads + 1, #N.toc do
    local e = N.toc[i]
    if e.number ~= "" and rank[e.level] then
      if rank[e.level] ~= level then return el end
      heads = i
      local s = e.number
      if e.level == "chapter" then
        s = (s:match("^%u$") and names.appendix or names.chapter) .. " " .. s .. "."
      end
      el.content:insert(1, text(s))
      el.content:insert(2, pandoc.Space())
      return el
    end
  end
  return el
end

local function figure(el)
  if #el.caption.long > 0 then
    figures = figures + 1
    prefix_caption(el.caption, caption_prefix("lof", figures, names.figure))
  end
  if word then return el, false end
  local out = pandoc.Blocks({})
  local caption = #el.caption.long > 0 and pandoc.utils.blocks_to_inlines(el.caption.long) or pandoc.Inlines({})
  local images = {}
  el.content:walk({ Image = function(i) images[#images + 1] = i end })
  if #images == 0 then
    out:extend(el.content)
  else
    for _, i in ipairs(images) do
      out:insert(pandoc.Para({ pandoc.Image(#images == 1 and caption or i.caption, i.src) }))
    end
  end
  if #caption > 0 then out:insert(pandoc.Para({ pandoc.Emph(caption) })) end
  return out, false
end

local function simple_table(el)
  local out = pandoc.Blocks({})
  if #el.caption.long > 0 then
    tables = tables + 1
    prefix_caption(el.caption, caption_prefix("lot", tables, names.table))
  end
  each_cell(el, flat_cell)
  if word then return el, false end
  if #el.caption.long > 0 then
    out:insert(pandoc.Para({ pandoc.Strong(pandoc.utils.blocks_to_inlines(el.caption.long)) }))
    el.caption = pandoc.Caption()
  end
  for i, spec in ipairs(el.colspecs) do el.colspecs[i] = { spec[1], nil } end
  each_cell(el, function(c) c.contents = cell_inline(c.contents) end)
  out:insert(el)
  return out, false
end

local function div(el)
  if has_class(el, "ollmhead") then
    if word then return layout(el, pandoc.AlignCenter, { 0.4, 0.6 }, "Ollm Small Center").content, false end
    return el.content, false
  end
  if has_class(el, "ollmsign") then
    if word then return layout(el, pandoc.AlignLeft, { 0.48, 0.52 }, "Ollm Small").content, false end
    return el.content, false
  end
  if has_class(el, "titlepage") and word then
    el = el:walk({
      Table = function(t) t.attributes["custom-style"] = "Ollm Plain"; return t end,
      HorizontalRule = function() return {} end,
    })
    return centre(el.content)
  end
  if has_class(el, "center") and word then return centre(el.content) end
  if el.attributes["custom-style"] then return nil end
  return el.content
end

local function tidy(blocks)
  local out = pandoc.Blocks({})
  for _, b in ipairs(blocks) do
    local m = marker(b)
    if m == "contents" or m == "figurelist" or m == "tablelist" then
      out:extend(contents(m))
    elseif m == "refs" then
      out:insert(pandoc.Div({}, pandoc.Attr("refs")))
    elseif m == "pagebreak" then
      if word and #out > 0 and not (out[#out].t == "RawBlock" and out[#out].text:match('type="page"')) then
        out:insert(page_break())
      end
    else
      if word and D.chapters and b.t == "Header" and b.level == 1 and #out > 0
        and out[#out].t == "RawBlock" and out[#out].text:match('type="page"') then
        out:remove(#out)
      end
      if b.t == "RawBlock" and out[#out] and b.text:match('type="page"') and out[#out].text == b.text then
      else
        out:insert(b)
      end
    end
  end
  while #out > 0 and out[#out].t == "RawBlock" and out[#out].text:match('type="page"') do out:remove(#out) end
  return out
end

local function own_line(el)
  local out, part = pandoc.Blocks({}), pandoc.Inlines({})
  local function flush()
    while #part > 0 and (part[1].t == "Space" or part[1].t == "SoftBreak") do part:remove(1) end
    while #part > 0 and (part[#part].t == "Space" or part[#part].t == "SoftBreak") do part:remove(#part) end
    if #part > 0 then out:insert(pandoc.Para(part)) end
    part = pandoc.Inlines({})
  end
  for _, i in ipairs(el.content) do
    if i.t == "Math" and i.mathtype == "DisplayMath" then
      flush()
      out:insert(pandoc.Para({ i }))
    else
      part:insert(i)
    end
  end
  flush()
  return out
end

local function meta_inlines(v)
  if pandoc.utils.type(v) == "Inlines" then return v end
  if pandoc.utils.type(v) == "Blocks" then return pandoc.utils.blocks_to_inlines(v) end
  return pandoc.Inlines(pandoc.utils.stringify(v))
end

function Pandoc(doc)
  doc = doc:walk({ Link = reference, Cite = cite })
  doc = doc:walk({ traverse = "topdown", Figure = figure, Table = simple_table })
  doc = doc:walk({ traverse = "topdown", Div = div })
  doc = doc:walk({ Header = header })
  doc.blocks = tidy(doc.blocks)
  if not word then
    doc = doc:walk({
      Para = own_line,
      Math = function(el)
        local inner = el.text:match("^%s*\\begin{equation%*?}(.*)\\end{equation%*?}%s*$")
        if inner then el.text = inner:match("^%s*(.-)%s*$") end
        return el
      end,
      Image = function(el) el.attributes = {}; el.identifier = ""; el.classes = {}; return el end,
      Header = function(el) el.identifier = ""; el.classes = {}; return el end,
    })
    if D.title and doc.meta.title then
      doc = doc:walk({ Header = function(el) el.level = math.min(el.level + 1, 6); return el end })
      local front = pandoc.Blocks({ pandoc.Header(1, meta_inlines(doc.meta.title)) })
      for _, key in ipairs({ "author", "date" }) do
        local v = doc.meta[key]
        if v and pandoc.utils.type(v) == "List" then
          for _, x in ipairs(v) do front:insert(pandoc.Para(meta_inlines(x))) end
        elseif v then
          front:insert(pandoc.Para(meta_inlines(v)))
        end
      end
      front:extend(doc.blocks)
      doc.blocks = front
    end
    if doc.meta.abstract then
      local at = 1
      while doc.blocks[at] and at <= #doc.blocks and (doc.blocks[at].t ~= "Header" or doc.blocks[at].level == 1 and D.title) do at = at + 1 end
      local abstract = pandoc.Blocks({ pandoc.Para({ pandoc.Strong({ text(names.abstract) }) }) })
      if pandoc.utils.type(doc.meta.abstract) == "Blocks" then
        abstract:extend(doc.meta.abstract)
      else
        abstract:insert(pandoc.Para(meta_inlines(doc.meta.abstract)))
      end
      for i, b in ipairs(abstract) do doc.blocks:insert(at + i - 1, b) end
    end
    doc.meta = pandoc.Meta({ bibliography = doc.meta.bibliography, nocite = doc.meta.nocite, csl = doc.meta.csl })
  elseif not D.title then
    doc.meta = pandoc.Meta({ lang = D.lang, bibliography = doc.meta.bibliography, nocite = doc.meta.nocite, csl = doc.meta.csl, abstract = doc.meta.abstract, ["abstract-title"] = names.abstract })
  else
    doc.meta.lang = D.lang
    doc.meta["abstract-title"] = names.abstract
  end
  return doc
end
