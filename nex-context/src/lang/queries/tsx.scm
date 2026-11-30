; TSX: everything in typescript.scm (Tsx's query is that file followed by this one), plus the
; components used in JSX, as in javascript.scm (lowercase names are HTML elements).
((jsx_opening_element name: (identifier) @name) @reference.call
  (#match? @name "^[A-Z]"))
((jsx_self_closing_element name: (identifier) @name) @reference.call
  (#match? @name "^[A-Z]"))
