package zig

import (
	"path"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/treesitter"

	"github.com/bazelbuild/bazel-gazelle/language"
)

type module struct {
	root string
	name string
}

func addedModules(src []byte) []module {
	tree := treesitter.Parse(grammar(), common.StripBOM(src))
	defer tree.Release()
	if tree.Root == nil {
		return nil
	}
	var modules []module
	tree.Walk(tree.Root, func(n *treesitter.Node) bool {
		args := callArguments(tree, n, "addModule")
		if len(args) != 2 || tree.Type(args[0]) != "string" {
			return true
		}
		if root := rootSourceFile(tree, args[1]); root != "" {
			modules = append(modules, module{root: path.Clean(root), name: stringContent(tree, args[0])})
		}
		return true
	})
	return modules
}

func callArguments(tree *treesitter.Tree, n *treesitter.Node, method string) []*treesitter.Node {
	if tree.Type(n) != "call_expression" {
		return nil
	}
	callee := tree.FirstChild(n, "field_expression")
	list := tree.FirstChild(n, "arguments")
	if callee == nil || list == nil || !strings.HasSuffix(tree.Text(callee), "."+method) {
		return nil
	}
	var args []*treesitter.Node
	for _, c := range list.Children() {
		if kind := tree.Type(c); kind != "(" && kind != ")" && kind != "," && kind != "comment" {
			args = append(args, c)
		}
	}
	return args
}

func rootSourceFile(tree *treesitter.Tree, options *treesitter.Node) string {
	list := tree.FirstChild(options, "initializer_list")
	if list == nil {
		return ""
	}
	for _, f := range list.Children() {
		if tree.Type(f) != "assignment_expression" {
			continue
		}
		kids := f.Children()
		if len(kids) != 3 || tree.Text(kids[0]) != ".root_source_file" {
			continue
		}
		args := callArguments(tree, kids[2], "path")
		if len(args) == 1 && tree.Type(args[0]) == "string" {
			return stringContent(tree, args[0])
		}
	}
	return ""
}

func declaredModule(args language.GenerateArgs, fail common.FailFunc) module {
	dir, pkg, within := args.Dir, args.Rel, ""
	for {
		content, ok := common.ReadReported(fail, languageName, dir, pkg, buildScriptFile)
		if ok {
			return onlyModuleUnder(addedModules(content), within)
		}
		if pkg == "" {
			return module{}
		}
		within = path.Join(path.Base(pkg), within)
		dir, pkg = path.Dir(dir), path.Dir(pkg)
		if pkg == "." {
			pkg = ""
		}
	}
}

func onlyModuleUnder(modules []module, within string) module {
	var under []module
	for _, m := range modules {
		if within != "" {
			rest, ok := strings.CutPrefix(m.root, within+"/")
			if !ok {
				continue
			}
			m.root = rest
		}
		if !slices.Contains(under, m) {
			under = append(under, m)
		}
	}
	if len(under) != 1 {
		return module{}
	}
	return under[0]
}
