package main

import (
	"io"
	"log"
	"os"
	"path/filepath"
	"sort"
	"strings"

	"github.com/devhusdk/rules_dx/go/private/tools/analysis/errcheck"
	"github.com/devhusdk/rules_dx/go/private/tools/analysis/gotype"
	"github.com/devhusdk/rules_dx/go/private/tools/analysis/govet"
	"github.com/devhusdk/rules_dx/go/private/tools/analysis/staticcheck"
	"github.com/devhusdk/rules_dx/go/private/tools/analysis/unit"
	"github.com/devhusdk/rules_dx/go/private/tools/gofumpt"
	"github.com/devhusdk/rules_dx/go/private/tools/modfmt"

	"github.com/devhusdk/rules_dx/tools/docs/go/godoc"
)

type tool func(args []string, stdout, stderr io.Writer) int

var tools = map[string]tool{
	"dx_godoc_json": func(args []string, _, stderr io.Writer) int { return godoc.Main(args, stderr) },
	"dx_gofumpt":    gofumpt.Main,
	"dx_golint": func(args []string, _, stderr io.Writer) int {
		return unit.Run("golint", []unit.Tool{errcheck.Tool, govet.Tool, staticcheck.Tool}, args, stderr)
	},
	"dx_gotype": func(args []string, _, stderr io.Writer) int { return gotype.Main(args, stderr) },
	"dx_modfmt": modfmt.Main,
}

func toolName(argv0 string) string {
	name := filepath.Base(argv0)
	name = strings.TrimSuffix(strings.TrimSuffix(name, ".exe"), ".EXE")
	return strings.ReplaceAll(name, "-", "_")
}

func run(argv []string, stdout, stderr io.Writer) int {
	name := toolName(argv[0])
	args := argv[1:]
	if name == "dx_go" && len(args) > 0 {
		name, args = toolName(args[0]), args[1:]
		os.Args = append([]string{name}, args...)
	}
	if t, ok := tools[name]; ok {
		return t(args, stdout, stderr)
	}
	names := make([]string, 0, len(tools))
	for n := range tools {
		names = append(names, n)
	}
	sort.Strings(names)
	log.New(stderr, "", 0).Printf("dx_go: unknown tool %q; run as or pass one of: %s", name, strings.Join(names, ", "))
	return 2
}

func main() {
	os.Exit(run(os.Args, os.Stdout, os.Stderr))
}
