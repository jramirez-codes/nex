; Rust tags. See lang/mod.rs for the captures.

; Definitions.
(function_item name: (identifier) @name) @definition.function
(function_signature_item name: (identifier) @name) @definition.function
(struct_item name: (type_identifier) @name) @definition.struct
(enum_item name: (type_identifier) @name) @definition.enum
(union_item name: (type_identifier) @name) @definition.union
(trait_item name: (type_identifier) @name) @definition.trait
(type_item name: (type_identifier) @name) @definition.type_alias
(mod_item name: (identifier) @name) @definition.module
(const_item name: (identifier) @name) @definition.constant
(static_item name: (identifier) @name) @definition.static
(macro_definition name: (identifier) @name) @definition.macro
(impl_item type: (_) @name) @definition.impl

; Calls.
(call_expression function: (identifier) @name) @reference.call
(call_expression
  function: (scoped_identifier path: (_) @qualifier name: (identifier) @name)) @reference.call
(call_expression function: (field_expression field: (field_identifier) @name)) @reference.call
(call_expression
  function: (generic_function function: (identifier) @name)) @reference.call
(call_expression
  function: (generic_function
    function: (scoped_identifier path: (_) @qualifier name: (identifier) @name))) @reference.call
(macro_invocation macro: (identifier) @name) @reference.call

; Trait implementations.
(impl_item trait: (type_identifier) @name) @reference.implementation
(impl_item
  trait: (scoped_type_identifier name: (type_identifier) @name)) @reference.implementation

; Types named.
(type_identifier) @name @reference.type
