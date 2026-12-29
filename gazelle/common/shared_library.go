package common

const RustLanguage = "rust"

const NodeAddonKind = "javascript_extension"

func SharedLibrarySpec(pkg string) string { return "shared library of //" + pkg }
