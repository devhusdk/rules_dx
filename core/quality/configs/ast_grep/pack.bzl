"""Renders the ast-grep rule pack: one rule per tool and language that finds the tool's suppression markers."""

load("//core/quality:suppression_markers.bzl", "GUARDED_TOOLS", "ignore_pattern", "parsed_languages", "suppression_message", "suppression_rule")

visibility(["//core/..."])

_KINDS = {
    "c": ["comment", "preproc_call"],
    "cpp": ["comment", "preproc_call"],
    "csharp": ["attribute", "comment", "preproc_pragma"],
    "elixir": ["comment", "unary_operator"],
    "haskell": ["comment", "haddock", "pragma"],
    "java": ["annotation", "block_comment", "line_comment", "marker_annotation"],
    "kotlin": ["annotation", "file_annotation", "line_comment", "multiline_comment"],
    "scala": ["annotation", "block_comment", "comment"],
    "swift": ["attribute", "comment", "multiline_comment"],
}

_PLAIN_UNSAFE = [": ", " #", "'", "\""]

def _yaml(text):
    if text[0] in "-?:,[]{}#&*!|>'\"%@` " or text[-1] in " :" or [s for s in _PLAIN_UNSAFE if s in text]:
        return json.encode(text)
    return text

def _kinds(language):
    kinds = _KINDS.get(language, ["comment"])
    if len(kinds) == 1:
        return ["  kind: " + kinds[0]]
    return ["  any:"] + ["    - kind: " + kind for kind in kinds]

def _rule(tool, forms, language, banned):
    return [
        "---",
        "id: " + suppression_rule(tool),
        "language: " + language,
        "message: " + _yaml(suppression_message(tool)),
    ] + (["metadata:", "  ignores: banned"] if banned else []) + [
        "rule:",
    ] + _kinds(language) + [
        "  regex: " + _yaml("|".join([ignore_pattern(form) for form in forms])),
        "severity: error",
    ]

_GUARDS = r"""---
id: skipped_test
language: cpp
message: Do not skip a test without a reason. Write the reason in a comment on the line above.
severity: error
rule:
  not:
    any:
      - follows: {kind: comment, stopBy: neighbor}
      - inside:
          stopBy: {any: [{kind: function_definition}, {kind: compound_statement}]}
          follows: {kind: comment, stopBy: neighbor}
  any:
    - kind: function_definition
      all:
        - has: {field: declarator, has: {field: declarator, regex: "^(TEST|TEST_F|TEST_P|TYPED_TEST|TYPED_TEST_P)$"}}
        - has: {field: declarator, has: {field: parameters, has: {kind: parameter_declaration, regex: "^DISABLED_"}}}
    - kind: expression_statement
      regex: "^(GTEST_)?SKIP *[(] *[)] *;$"
    - kind: call_expression
      regex: "^doctest::skip *[(] *(true)? *[)]$"
    - kind: string_literal
      regex: "\\[([.][^\\]]*|!mayfail|!shouldfail)\\]"
      inside: {stopBy: end, regex: "^(TEMPLATE_)?TEST_CASE"}
---
id: skipped_test
language: java
message: Do not skip a test without a reason. Give it to the annotation, or write it in a comment on the line above.
severity: error
rule:
  any: [{kind: marker_annotation}, {kind: annotation}]
  regex: "^@([A-Za-z_][A-Za-z0-9_]*[.])*(Ignore|Disabled)([(][[:space:]]*[)])?$"
  not:
    any:
      - follows: {any: [{kind: line_comment}, {kind: block_comment}], stopBy: neighbor}
      - inside:
          stopBy: {any: [{kind: method_declaration}, {kind: class_declaration}, {kind: record_declaration}, {kind: interface_declaration}, {kind: enum_declaration}]}
          follows: {any: [{kind: line_comment}, {kind: block_comment}], stopBy: neighbor}
---
id: skipped_test
language: kotlin
message: Do not skip a test without a reason. Give it to the annotation, or write it in a comment on the line above.
severity: error
rule:
  any: [{kind: annotation}]
  regex: "^@([A-Za-z_][A-Za-z0-9_]*[.])*(Ignore|Disabled)([(][[:space:]]*[)])?$"
  not:
    any:
      - follows: {any: [{kind: line_comment}, {kind: multiline_comment}], stopBy: neighbor}
      - inside:
          stopBy: {any: [{kind: function_declaration}, {kind: class_declaration}, {kind: object_declaration}]}
          follows: {any: [{kind: line_comment}, {kind: multiline_comment}], stopBy: neighbor}
---
id: disabled_warning
language: python
message: Do not turn off compiler warnings without a reason. Fix the cause, or write the reason in a comment on the line above.
severity: error
rule:
  kind: string
  regex: "^[\"']-(w|Wno-[^\"']*)[\"']$"
  inside:
    stopBy: end
    kind: keyword_argument
    has: {field: name, regex: "^(host_)?c(xx|only)?opts$"}
  not:
    any:
      - follows: {kind: comment, stopBy: neighbor}
      - inside:
          stopBy: {kind: keyword_argument}
          follows: {kind: comment, stopBy: neighbor}
"""

def ast_grep_pack(banned):
    """Returns the lines of the rule pack: of the one that bans every ignore, or of the one that leaves out what the tools report."""
    lines = []
    for tool in GUARDED_TOOLS:
        forms = [form for form in tool.suppressions.ignores if banned or not form.enforced_by]
        for language in parsed_languages([suffix for form in forms for suffix in form.suffixes]):
            lines += _rule(tool, [form for form in forms if language in parsed_languages(form.suffixes)], language, banned)
    return lines + _GUARDS.strip().split("\n")

AST_GREP_PACKS = {
    name: "\n".join(ast_grep_pack(banned) + [""])
    for name, banned in {"ban.yml": True, "config.yml": False}.items()
}

GENERATED_CONFIGS = {"ast_grep/config.yml": AST_GREP_PACKS["config.yml"]}
