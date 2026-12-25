package main

import (
	"fmt"
	"os"
	"path/filepath"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/ocaml"
)

func run(out string, interfaces []string) error {
	lines := make([]string, 0, len(interfaces))
	for _, file := range interfaces {
		content, err := os.ReadFile(file)
		if err != nil {
			return err
		}
		module := ocaml.ModuleName(strings.TrimSuffix(filepath.Base(file), ".mli"))
		lines = append(lines, strings.Join(append([]string{module}, ocaml.InterfaceModules(content)...), " ")+"\n")
	}
	slices.Sort(lines)
	return os.WriteFile(out, []byte(strings.Join(lines, "")), 0o644)
}

func main() {
	if err := run(os.Args[1], os.Args[2:]); err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
}
