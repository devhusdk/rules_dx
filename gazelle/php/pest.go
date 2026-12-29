package php

import (
	"errors"
	"io/fs"
	"path"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/treesitter"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/resolve"
)

const pestClass = `Pest\TestSuite`

var pestCalls = []string{"arch", "describe", "it", "test", "todo"}

var pestFiles = []string{"Expectations.php", "Helpers.php", "Pest.php"}

var pestFolders = []string{"Expectations", "Helpers"}

const datasets = "Datasets"

func declaresPestTest(tree *treesitter.Tree) bool {
	if tree.Root == nil {
		return false
	}
	var testCall func(n *treesitter.Node) bool
	testCall = func(n *treesitter.Node) bool {
		children := n.Children()
		switch tree.Type(n) {
		case "namespace_definition", "compound_statement":
			return slices.ContainsFunc(children, testCall)
		case "expression_statement", "member_call_expression":
			return len(children) > 0 && testCall(children[0])
		case "function_call_expression":
			return len(children) > 0 && slices.Contains(pestCalls, strings.TrimPrefix(tree.Text(children[0]), `\`))
		}
		return false
	}
	return slices.ContainsFunc(tree.Root.Children(), testCall)
}

func parseTestImports(content []byte) []string {
	names := parseImports(content)
	if parseFile(content).pest && !slices.Contains(names, pestClass) {
		names = append(names, pestClass)
	}
	return names
}

func pestSpec(file string) resolve.ImportSpec {
	return resolve.ImportSpec{Lang: languageName, Imp: "pest //" + file}
}

func pestTestFolder(dir string) string {
	for folder := range common.Ancestors(dir) {
		if slices.Contains(testDirs, path.Base(folder)) {
			return folder
		}
	}
	return dir
}

func isPestBootFile(file string) bool {
	folders := strings.Split(path.Dir(file), "/")
	i := len(folders) - 1
	for i >= 0 && !slices.Contains(testDirs, folders[i]) {
		i--
	}
	if i < 0 {
		return false
	}
	below := folders[i+1:]
	if len(below) == 0 && slices.Contains(pestFiles, path.Base(file)) {
		return true
	}
	if len(below) > 0 && slices.Contains(pestFolders, below[0]) {
		return true
	}
	return path.Base(file) == datasets+".php" || slices.Contains(below, datasets)
}

func pestBootCandidates(c *config.Config, dir string) []string {
	top := pestTestFolder(dir)
	var found []string
	walk := func(folder string) {
		err := common.WalkDir(c, folder, func(rel string, entry fs.DirEntry, err error) error {
			switch {
			case errors.Is(err, fs.ErrNotExist):
				return nil
			case err != nil:
				return err
			case !entry.IsDir() && isSupported(rel):
				found = append(found, rel)
			}
			return nil
		})
		if err != nil {
			common.NoteSkipped(languageName, folder, err)
		}
	}
	for _, name := range pestFiles {
		found = append(found, path.Join(top, name))
	}
	for _, name := range pestFolders {
		walk(path.Join(top, name))
	}
	for folder := range common.Ancestors(dir) {
		found = append(found, path.Join(folder, datasets+".php"))
		walk(path.Join(folder, datasets))
		if folder == top {
			break
		}
	}
	return found
}

func loadedByPest(c *config.Config, ix *resolve.RuleIndex, srcs []string, from label.Label) []string {
	var loaded []string
	for _, src := range srcs {
		dir := path.Dir(path.Join(from.Pkg, src))
		if dir == "." {
			dir = ""
		}
		for _, file := range pestBootCandidates(c, dir) {
			spec := pestSpec(file)
			if len(ix.FindRulesByImportWithConfig(c, spec, languageName)) > 0 && !slices.Contains(loaded, spec.Imp) {
				loaded = append(loaded, spec.Imp)
			}
		}
	}
	return loaded
}
