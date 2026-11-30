; Go tags. See lang/mod.rs for the captures.

; Definitions.
(function_declaration name: (identifier) @name) @definition.function
(method_declaration name: (field_identifier) @name) @definition.method
(type_spec name: (type_identifier) @name type: (struct_type)) @definition.struct
(type_spec name: (type_identifier) @name type: (interface_type)) @definition.interface
(type_spec
  name: (type_identifier) @name
  type: [
    (type_identifier)
    (pointer_type)
    (map_type)
    (slice_type)
    (array_type)
    (function_type)
    (channel_type)
    (qualified_type)
    (generic_type)
    (parenthesized_type)
  ]) @definition.type_alias
(type_alias name: (type_identifier) @name) @definition.type_alias
(method_elem name: (field_identifier) @name) @definition.method
; Package-level only, like vars: a const inside a function body is not a symbol.
(source_file (const_declaration (const_spec name: (identifier) @name) @definition.constant))
(source_file (var_declaration (var_spec name: (identifier) @name) @definition.variable))
(source_file
  (var_declaration (var_spec_list (var_spec name: (identifier) @name) @definition.variable)))

; Calls.
(call_expression function: (identifier) @name) @reference.call
(call_expression
  function: (selector_expression
    operand: (_) @qualifier
    field: (field_identifier) @name)) @reference.call

; Types named.
(type_identifier) @name @reference.type
(qualified_type
  package: (package_identifier) @qualifier
  name: (type_identifier) @name) @reference.type
