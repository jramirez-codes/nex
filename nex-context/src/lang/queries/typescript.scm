; TypeScript and TSX tags. See lang/mod.rs for the captures.

; Definitions.
(function_declaration name: (identifier) @name) @definition.function
(generator_function_declaration name: (identifier) @name) @definition.function
(class_declaration name: (type_identifier) @name) @definition.class
(abstract_class_declaration name: (type_identifier) @name) @definition.class
(method_definition name: (property_identifier) @name) @definition.method
(interface_declaration name: (type_identifier) @name) @definition.interface
(interface_body (method_signature name: (property_identifier) @name) @definition.method)
(type_alias_declaration name: (type_identifier) @name) @definition.type_alias
(enum_declaration name: (identifier) @name) @definition.enum

; A variable holding a function is a function, wherever it is.
(variable_declarator
  name: (identifier) @name
  value: [(arrow_function) (function_expression)]) @definition.function

; Other variables count only at module level. Their values are listed so that functions, which
; are captured above, don't match here too.
(program
  (lexical_declaration "const"
      (variable_declarator
      name: (identifier) @name
      value: [
        (array)
        (as_expression)
        (assignment_expression)
        (augmented_assignment_expression)
        (await_expression)
        (binary_expression)
        (call_expression)
        (class)
        (false)
        (generator_function)
        (identifier)
        (instantiation_expression)
        (member_expression)
        (meta_property)
        (new_expression)
        (non_null_expression)
        (null)
        (number)
        (object)
        (parenthesized_expression)
        (regex)
        (satisfies_expression)
        (string)
        (subscript_expression)
        (template_string)
        (ternary_expression)
        (this)
        (true)
        (unary_expression)
        (undefined)
        (update_expression)
      ]) @definition.constant))
(program
  (export_statement
    (lexical_declaration "const"
        (variable_declarator
        name: (identifier) @name
        value: [
          (array)
          (as_expression)
          (assignment_expression)
          (augmented_assignment_expression)
          (await_expression)
          (binary_expression)
          (call_expression)
          (class)
          (false)
          (generator_function)
          (identifier)
          (instantiation_expression)
          (member_expression)
          (meta_property)
          (new_expression)
          (non_null_expression)
          (null)
          (number)
          (object)
          (parenthesized_expression)
          (regex)
          (satisfies_expression)
          (string)
          (subscript_expression)
          (template_string)
          (ternary_expression)
          (this)
          (true)
          (unary_expression)
          (undefined)
          (update_expression)
        ]) @definition.constant)))
(program
  (lexical_declaration "let"
      (variable_declarator
      name: (identifier) @name
      value: [
        (array)
        (as_expression)
        (assignment_expression)
        (augmented_assignment_expression)
        (await_expression)
        (binary_expression)
        (call_expression)
        (class)
        (false)
        (generator_function)
        (identifier)
        (instantiation_expression)
        (member_expression)
        (meta_property)
        (new_expression)
        (non_null_expression)
        (null)
        (number)
        (object)
        (parenthesized_expression)
        (regex)
        (satisfies_expression)
        (string)
        (subscript_expression)
        (template_string)
        (ternary_expression)
        (this)
        (true)
        (unary_expression)
        (undefined)
        (update_expression)
      ]) @definition.variable))
(program
  (export_statement
    (lexical_declaration "let"
        (variable_declarator
        name: (identifier) @name
        value: [
          (array)
          (as_expression)
          (assignment_expression)
          (augmented_assignment_expression)
          (await_expression)
          (binary_expression)
          (call_expression)
          (class)
          (false)
          (generator_function)
          (identifier)
          (instantiation_expression)
          (member_expression)
          (meta_property)
          (new_expression)
          (non_null_expression)
          (null)
          (number)
          (object)
          (parenthesized_expression)
          (regex)
          (satisfies_expression)
          (string)
          (subscript_expression)
          (template_string)
          (ternary_expression)
          (this)
          (true)
          (unary_expression)
          (undefined)
          (update_expression)
        ]) @definition.variable)))
(program
  (lexical_declaration "let"
      (variable_declarator
      name: (identifier) @name
      !value) @definition.variable))
(program
  (export_statement
    (lexical_declaration "let"
        (variable_declarator
        name: (identifier) @name
        !value) @definition.variable)))
(program
  (variable_declaration
      (variable_declarator
      name: (identifier) @name
      value: [
        (array)
        (as_expression)
        (assignment_expression)
        (augmented_assignment_expression)
        (await_expression)
        (binary_expression)
        (call_expression)
        (class)
        (false)
        (generator_function)
        (identifier)
        (instantiation_expression)
        (member_expression)
        (meta_property)
        (new_expression)
        (non_null_expression)
        (null)
        (number)
        (object)
        (parenthesized_expression)
        (regex)
        (satisfies_expression)
        (string)
        (subscript_expression)
        (template_string)
        (ternary_expression)
        (this)
        (true)
        (unary_expression)
        (undefined)
        (update_expression)
      ]) @definition.variable))
(program
  (export_statement
    (variable_declaration
        (variable_declarator
        name: (identifier) @name
        value: [
          (array)
          (as_expression)
          (assignment_expression)
          (augmented_assignment_expression)
          (await_expression)
          (binary_expression)
          (call_expression)
          (class)
          (false)
          (generator_function)
          (identifier)
          (instantiation_expression)
          (member_expression)
          (meta_property)
          (new_expression)
          (non_null_expression)
          (null)
          (number)
          (object)
          (parenthesized_expression)
          (regex)
          (satisfies_expression)
          (string)
          (subscript_expression)
          (template_string)
          (ternary_expression)
          (this)
          (true)
          (unary_expression)
          (undefined)
          (update_expression)
        ]) @definition.variable)))
(program
  (variable_declaration
      (variable_declarator
      name: (identifier) @name
      !value) @definition.variable))
(program
  (export_statement
    (variable_declaration
        (variable_declarator
        name: (identifier) @name
        !value) @definition.variable)))

; Calls.
((call_expression function: (identifier) @name) @reference.call
  (#not-eq? @name "require"))
(call_expression
  function: (member_expression object: (_) @qualifier property: (property_identifier) @name)) @reference.call
(new_expression constructor: (identifier) @name) @reference.call
(new_expression
  constructor: (member_expression object: (_) @qualifier property: (property_identifier) @name)) @reference.call

; Classes and interfaces implemented or extended.
(class_heritage (extends_clause value: (identifier) @name @reference.implementation))
(class_heritage
  (extends_clause
    value: (member_expression object: (_) @qualifier property: (property_identifier) @name) @reference.implementation))
(class_heritage (implements_clause (type_identifier) @name @reference.implementation))
(class_heritage (implements_clause (generic_type name: (type_identifier) @name) @reference.implementation))
(class_heritage
  (implements_clause (nested_type_identifier name: (type_identifier) @name) @reference.implementation))
(class_heritage
  (implements_clause
    (generic_type name: (nested_type_identifier name: (type_identifier) @name)) @reference.implementation))
(extends_type_clause type: (type_identifier) @name @reference.implementation)
(extends_type_clause type: (generic_type name: (type_identifier) @name) @reference.implementation)
(extends_type_clause type: (nested_type_identifier name: (type_identifier) @name) @reference.implementation)
(extends_type_clause
  type: (generic_type name: (nested_type_identifier name: (type_identifier) @name)) @reference.implementation)

; Types named.
(type_identifier) @name @reference.type
