; JavaScript tags: typescript.scm without the TypeScript-only nodes, plus JSX. See lang/mod.rs
; for the captures.

; Definitions.
(function_declaration name: (identifier) @name) @definition.function
(generator_function_declaration name: (identifier) @name) @definition.function
(class_declaration name: (identifier) @name) @definition.class
(method_definition name: (property_identifier) @name) @definition.method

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
        (assignment_expression)
        (augmented_assignment_expression)
        (await_expression)
        (binary_expression)
        (call_expression)
        (class)
        (false)
        (generator_function)
        (identifier)
        (jsx_element)
        (jsx_self_closing_element)
        (member_expression)
        (meta_property)
        (new_expression)
        (null)
        (number)
        (object)
        (parenthesized_expression)
        (regex)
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
          (assignment_expression)
          (augmented_assignment_expression)
          (await_expression)
          (binary_expression)
          (call_expression)
          (class)
          (false)
          (generator_function)
          (identifier)
          (jsx_element)
          (jsx_self_closing_element)
          (member_expression)
          (meta_property)
          (new_expression)
          (null)
          (number)
          (object)
          (parenthesized_expression)
          (regex)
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
        (assignment_expression)
        (augmented_assignment_expression)
        (await_expression)
        (binary_expression)
        (call_expression)
        (class)
        (false)
        (generator_function)
        (identifier)
        (jsx_element)
        (jsx_self_closing_element)
        (member_expression)
        (meta_property)
        (new_expression)
        (null)
        (number)
        (object)
        (parenthesized_expression)
        (regex)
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
          (assignment_expression)
          (augmented_assignment_expression)
          (await_expression)
          (binary_expression)
          (call_expression)
          (class)
          (false)
          (generator_function)
          (identifier)
          (jsx_element)
          (jsx_self_closing_element)
          (member_expression)
          (meta_property)
          (new_expression)
          (null)
          (number)
          (object)
          (parenthesized_expression)
          (regex)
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
        (assignment_expression)
        (augmented_assignment_expression)
        (await_expression)
        (binary_expression)
        (call_expression)
        (class)
        (false)
        (generator_function)
        (identifier)
        (jsx_element)
        (jsx_self_closing_element)
        (member_expression)
        (meta_property)
        (new_expression)
        (null)
        (number)
        (object)
        (parenthesized_expression)
        (regex)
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
          (assignment_expression)
          (augmented_assignment_expression)
          (await_expression)
          (binary_expression)
          (call_expression)
          (class)
          (false)
          (generator_function)
          (identifier)
          (jsx_element)
          (jsx_self_closing_element)
          (member_expression)
          (meta_property)
          (new_expression)
          (null)
          (number)
          (object)
          (parenthesized_expression)
          (regex)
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

; Components used in JSX (lowercase names are HTML elements).
((jsx_opening_element name: (identifier) @name) @reference.call
  (#match? @name "^[A-Z]"))
((jsx_self_closing_element name: (identifier) @name) @reference.call
  (#match? @name "^[A-Z]"))

; Classes extended.
(class_heritage (identifier) @name @reference.implementation)
(class_heritage
  (member_expression object: (_) @qualifier property: (property_identifier) @name) @reference.implementation)
