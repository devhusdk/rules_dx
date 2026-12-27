package elixir

import (
	_ "embed"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/erlang/otp"
)

//go:embed stdlib_modules.txt
var stdlibModulesText string

var stdlibModules = parseStdlib(stdlibModulesText)

func parseStdlib(text string) map[string]bool {
	out := make(map[string]bool)
	for line := range strings.SplitSeq(text, "\n") {
		line = strings.TrimSpace(line)
		if line != "" && !strings.HasPrefix(line, "#") {
			out[line] = true
		}
	}
	return out
}

func IsStdLib(name string) bool {
	return stdlibModules[name] || otp.IsModule(name) || name == "elixir" || strings.HasPrefix(name, "elixir_")
}

func Candidates(name string) []string {
	var out []string
	for i := strings.LastIndexByte(name, '.'); i > 0; i = strings.LastIndexByte(name[:i], '.') {
		out = append(out, name[:i])
	}
	return out
}
