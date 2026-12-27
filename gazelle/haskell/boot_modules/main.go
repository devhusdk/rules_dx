package main

import (
	"context"
	"fmt"
	"maps"
	"os"
	"os/exec"
	"path/filepath"
	"slices"
	"strings"
)

const base = "base"

func fields(registration string) map[string]string {
	found := make(map[string]string)
	name := ""
	for line := range strings.Lines(registration) {
		if key, value, ok := strings.Cut(line, ":"); ok && !strings.HasPrefix(line, " ") {
			name = key
			line = value
		}
		found[name] += line
	}
	return found
}

func exposed(list string) (own, reexported []string) {
	for item := range strings.SplitSeq(list, ",") {
		module, _, from := strings.Cut(item, " from ")
		if from {
			reexported = append(reexported, strings.TrimSpace(module))
		} else {
			own = append(own, strings.Fields(item)...)
		}
	}
	return own, reexported
}

func bootModules(dump string) (string, error) {
	owners := make(map[string]string)
	for registration := range strings.SplitSeq(dump, "\n---\n") {
		found := fields(registration)
		pkg := strings.TrimSpace(found["name"])
		if pkg == "" {
			return "", fmt.Errorf("a package of ghc-pkg dump has no name")
		}
		own, reexported := exposed(found["exposed-modules"])
		if pkg == base {
			own = append(own, reexported...)
		}
		for _, module := range own {
			if known, ok := owners[module]; ok && known != base && pkg != base {
				return "", fmt.Errorf("%s and %s both own %s", known, pkg, module)
			}
			if owners[module] != base {
				owners[module] = pkg
			}
		}
	}
	var text strings.Builder
	for _, module := range slices.Sorted(maps.Keys(owners)) {
		fmt.Fprintf(&text, "%s %s\n", module, owners[module])
	}
	return text.String(), nil
}

func run(ghc, out string) error {
	command := exec.CommandContext(context.Background(), filepath.Join(filepath.Dir(ghc), "ghc-pkg"), "dump", "--global")
	command.Stderr = os.Stderr
	dump, err := command.Output()
	if err != nil {
		return err
	}
	text, err := bootModules(string(dump))
	if err != nil {
		return err
	}
	return os.WriteFile(out, []byte(text), 0o644)
}

func main() {
	if err := run(os.Args[1], os.Args[2]); err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
}
