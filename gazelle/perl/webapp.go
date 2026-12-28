package perl

import (
	"path/filepath"
	"regexp"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/treesitter"

	"github.com/bazelbuild/bazel-gazelle/language"
)

const dancer = "Dancer2"

var (
	mojoConfigs = map[string]string{"Config": ".conf", "NotYAMLConfig": ".yml"}
	capitalRe   = regexp.MustCompile(`[A-Z]?[^A-Z]*`)
)

func settingsFiles(args language.GenerateArgs, srcs []string) ([]string, error) {
	var files []string
	for _, src := range srcs {
		module := ModuleName(args.Rel, src)
		if !strings.HasPrefix(src, libDir+"/") || module == "" {
			continue
		}
		content, err := common.ReadSource(filepath.Join(args.Dir, filepath.FromSlash(src)))
		if err != nil {
			return nil, err
		}
		named := settingsOf(module, content)
		for _, name := range args.RegularFiles {
			if named(name) {
				files = append(files, name)
			}
		}
	}
	return files, nil
}

func settingsOf(module string, content []byte) func(name string) bool {
	loadsDancer := slices.Contains(ParseImports(content), dancer)
	exts := configPlugins(content)
	app := moniker(module)
	return func(name string) bool {
		return loadsDancer && name == "config.yml" || slices.ContainsFunc(exts, func(ext string) bool {
			mode, found := strings.CutPrefix(name, app)
			mode, matches := strings.CutSuffix(mode, ext)
			return found && matches && (mode == "" || strings.LastIndex(mode, ".") == 0)
		})
	}
}

func configPlugins(content []byte) []string {
	tree := treesitter.Parse(grammar(), content)
	defer tree.Release()
	var exts []string
	if tree.Root == nil {
		return nil
	}
	tree.Walk(tree.Root, func(n *treesitter.Node) bool {
		if tree.Type(n) == "method_call_expression" && tree.Text(tree.FirstChild(n, "method")) == "plugin" {
			for _, plugin := range firstName(tree, n) {
				if ext, found := mojoConfigs[plugin]; found {
					exts = append(exts, ext)
				}
			}
		}
		return true
	})
	return exts
}

func moniker(module string) string {
	if module[0] < 'A' || module[0] > 'Z' {
		return module
	}
	parts := strings.Split(module, "::")
	for i, part := range parts {
		words := slices.DeleteFunc(capitalRe.FindAllString(part, -1), func(word string) bool { return word == "" })
		parts[i] = strings.ToLower(strings.Join(words, "_"))
	}
	return strings.Join(parts, "-")
}
