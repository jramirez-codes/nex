; Python tags. See lang/mod.rs for the captures.

; Definitions. A function inside a class becomes a method in the extractor.
(function_definition name: (identifier) @name) @definition.function
(class_definition name: (identifier) @name) @definition.class

; Module-level assignments only: SHOUTING names are constants, others variables, and one
; annotated `TypeAlias` is a type alias.
(module (expression_statement (assignment left: (identifier) @name !type) @definition.constant)
  (#match? @name "^[A-Z][A-Z0-9_]*$"))
(module (expression_statement
  (assignment left: (identifier) @name type: (type) @_type) @definition.constant)
  (#match? @name "^[A-Z][A-Z0-9_]*$")
  (#not-match? @_type "^((typing|typing_extensions)\\.)?TypeAlias$"))
(module (expression_statement (assignment left: (identifier) @name !type) @definition.variable)
  (#not-match? @name "^[A-Z][A-Z0-9_]*$"))
(module (expression_statement
  (assignment left: (identifier) @name type: (type) @_type) @definition.variable)
  (#not-match? @name "^[A-Z][A-Z0-9_]*$")
  (#not-match? @_type "^((typing|typing_extensions)\\.)?TypeAlias$"))
(module (expression_statement
  (assignment left: (identifier) @name type: (type) @_type) @definition.type_alias)
  (#match? @_type "^((typing|typing_extensions)\\.)?TypeAlias$"))
(type_alias_statement left: (type (identifier) @name)) @definition.type_alias
(type_alias_statement left: (type (generic_type (identifier) @name))) @definition.type_alias

; Calls.
(call function: (identifier) @name) @reference.call
(call function: (attribute object: (_) @qualifier attribute: (identifier) @name)) @reference.call

; Superclasses.
(class_definition
  superclasses: (argument_list (identifier) @name @reference.implementation))
(class_definition
  superclasses: (argument_list
    (attribute object: (_) @qualifier attribute: (identifier) @name) @reference.implementation))

; Types named in annotations.
(type (identifier) @name @reference.type)
(type (attribute object: (_) @qualifier attribute: (identifier) @name) @reference.type)
(generic_type (identifier) @name @reference.type)
(type (subscript value: (identifier) @name) @reference.type)
(type (subscript value: (attribute object: (_) @qualifier attribute: (identifier) @name)) @reference.type)
