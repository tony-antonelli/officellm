local word = FORMAT == "docx"

function Pandoc(doc)
  if word then return doc end
  doc = doc:walk({
    Span = function(el) return el.content end,
    Div = function(el) return el.content end,
  })
  doc.meta = pandoc.Meta({})
  return doc
end
