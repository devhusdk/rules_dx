package ocaml

import (
	_ "embed"
	"strings"
)

//go:embed stdlib_modules.txt
var stdlibModulesText string

var stdlibModules = parseStdlibModules(stdlibModulesText)

func parseStdlibModules(text string) map[string][]string {
	out := make(map[string][]string)
	for line := range strings.SplitSeq(text, "\n") {
		if fields := strings.Fields(line); len(fields) > 0 {
			out[fields[0]] = fields[1:]
		}
	}
	return out
}

func IsStdLib(module string) bool {
	_, ok := stdlibModules[module]
	return ok
}

func inCompiler(module string) bool {
	_, library := toolchainLibraries[module]
	return library || IsStdLib(module)
}

var toolchainLibraries = map[string]string{
	"Event":      "@dx_ocaml_toolchains//:threads",
	"Str":        "@dx_ocaml_toolchains//:str",
	"Thread":     "@dx_ocaml_toolchains//:threads",
	"Unix":       "@dx_ocaml_toolchains//:unix",
	"UnixLabels": "@dx_ocaml_toolchains//:unix",
}
