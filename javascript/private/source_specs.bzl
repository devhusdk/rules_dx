"""Quality classes of the sources of JavaScript and TypeScript targets."""

visibility(["//javascript/private/...", "//typescript/private/..."])

JS_SOURCE_SPECS = [("javascript", ["js", "mjs", "cjs"]), ("jsx", "jsx")]

JS_SOURCE_EXTS = [".js", ".jsx", ".mjs", ".cjs"]

TS_SOURCE_EXTS = [".ts", ".tsx", ".mts", ".cts"]

JSON_SPECS = [("json", "json"), ("json5", "json5"), ("jsonc", "jsonc")]

JS_LIBRARY_SOURCE_SPECS = JS_SOURCE_SPECS + [("css", "css"), ("scss", "scss"), ("less", "less"), ("html", "html"), ("graphql", ["graphql", "gql"])] + JSON_SPECS

WEB_APP_HTML_SPEC = ("html", ["html", "htm"])

WEB_APP_TEXT_SPEC = ("text", "txt")

TS_DECLARATION_SUFFIXES = [".d.ts", ".d.mts", ".d.cts"]

TS_SOURCE_SPECS = [
    ("typescript", ["ts", "mts", "cts"]),
    ("tsx", "tsx"),
]
