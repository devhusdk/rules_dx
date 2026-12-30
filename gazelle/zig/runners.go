package zig

import (
	"path"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/treesitter"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
)

const testRunnerAttr = "test_runner"

const (
	runnerKind   = "filegroup"
	runnerSuffix = ".runner"
)

func testRunners(src []byte) map[string]string {
	tree := treesitter.Parse(grammar(), common.StripBOM(src))
	defer tree.Release()
	runners := make(map[string]string)
	if tree.Root == nil {
		return runners
	}
	declared := make(map[string]*treesitter.Node)
	var tests []*treesitter.Node
	tree.Walk(tree.Root, func(n *treesitter.Node) bool {
		if name, value := declaration(tree, n); value != nil {
			declared[name] = value
		}
		if args := callArguments(tree, n, "addTest"); len(args) == 1 {
			tests = append(tests, args[0])
		}
		return true
	})
	for _, options := range tests {
		runner := option(tree, options, ".test_runner")
		if runner == nil {
			continue
		}
		file := pathArgument(tree, option(tree, runner, ".path"))
		root := testRoot(tree, options, declared)
		if file != "" && root != "" {
			runners[path.Clean(root)] = path.Clean(file)
		}
	}
	return runners
}

func declaration(tree *treesitter.Tree, n *treesitter.Node) (string, *treesitter.Node) {
	if tree.Type(n) != "variable_declaration" {
		return "", nil
	}
	name := tree.FirstChild(n, "identifier")
	value := tree.FirstChild(n, "call_expression")
	if name == nil || value == nil {
		return "", nil
	}
	return tree.Text(name), value
}

func testRoot(tree *treesitter.Tree, options *treesitter.Node, declared map[string]*treesitter.Node) string {
	module := option(tree, options, ".root_module")
	if module == nil {
		return rootSourceFile(tree, options)
	}
	if value, ok := declared[tree.Text(module)]; ok {
		module = value
	}
	if args := callArguments(tree, module, "addModule"); len(args) == 2 {
		return rootSourceFile(tree, args[1])
	}
	if args := callArguments(tree, module, "createModule"); len(args) == 1 {
		return rootSourceFile(tree, args[0])
	}
	return ""
}

type runners struct {
	byRoot map[string]string
	local  []string
	nested []string
}

func runnersOf(script buildScript, pkg string) runners {
	found := runners{byRoot: make(map[string]string)}
	at := strings.TrimSuffix(strings.TrimSuffix(pkg, script.within), "/")
	for root, file := range testRunners(script.content) {
		if strings.Contains(file, "/") {
			continue
		}
		if script.within == "" {
			found.local = append(found.local, file)
			if strings.Contains(root, "/") {
				found.nested = append(found.nested, file)
			}
		}
		rest, ok := below(root, script.within)
		if !ok {
			continue
		}
		if script.within != "" {
			file = "//" + at + ":" + file + runnerSuffix
		}
		found.byRoot[rest] = file
	}
	slices.Sort(found.nested)
	found.nested = slices.Compact(found.nested)
	return found
}

func (r runners) set(test *rule.Rule, root string) {
	if runner, ok := r.byRoot[root]; ok {
		test.SetAttr(testRunnerAttr, runner)
	}
}

func exportRunners(args language.GenerateArgs, found runners, result *language.GenerateResult) {
	wanted := make(map[string]bool)
	visibility := "//" + args.Rel + ":__subpackages__"
	for _, file := range found.nested {
		if !slices.Contains(args.RegularFiles, file) {
			continue
		}
		name := file + runnerSuffix
		wanted[name] = true
		if common.ExistingRule(args.File, runnerKind, name) != nil {
			continue
		}
		r := rule.NewRule(runnerKind, name)
		r.SetAttr("srcs", []string{file})
		r.SetAttr("visibility", []string{visibility})
		result.Gen = append(result.Gen, r)
		result.Imports = append(result.Imports, nil)
	}
	if args.File == nil {
		return
	}
	for _, old := range args.File.Rules {
		if old.Kind() != runnerKind || !strings.HasSuffix(old.Name(), ".zig"+runnerSuffix) || wanted[old.Name()] || old.ShouldKeep() {
			continue
		}
		old.DelAttr("srcs")
		result.Empty = append(result.Empty, rule.NewRule(runnerKind, old.Name()))
	}
}
