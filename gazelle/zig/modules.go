package zig

import (
	"path"
	"path/filepath"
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

func libcRoots(src []byte, within string) map[string]bool {
	tree := treesitter.Parse(grammar(), common.StripBOM(src))
	defer tree.Release()
	roots := make(map[string]bool)
	if tree.Root == nil {
		return roots
	}
	tree.Walk(tree.Root, func(n *treesitter.Node) bool {
		var options *treesitter.Node
		if args := callArguments(tree, n, "addModule"); len(args) == 2 {
			options = args[1]
		}
		if args := callArguments(tree, n, "createModule"); len(args) == 1 {
			options = args[0]
		}
		if options == nil {
			return true
		}
		linked := option(tree, options, ".link_libc")
		if root := rootSourceFile(tree, options); root != "" && linked != nil && tree.Text(linked) == "true" {
			if rest, ok := below(path.Clean(root), within); ok {
				roots[rest] = true
			}
		}
		return true
	})
	return roots
}

func below(file, within string) (string, bool) {
	if within == "" {
		return file, true
	}
	return strings.CutPrefix(file, within+"/")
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

func option(tree *treesitter.Tree, options *treesitter.Node, name string) *treesitter.Node {
	list := tree.FirstChild(options, "initializer_list")
	if list == nil {
		return nil
	}
	for _, f := range list.Children() {
		if tree.Type(f) != "assignment_expression" {
			continue
		}
		if kids := f.Children(); len(kids) == 3 && tree.Text(kids[0]) == name {
			return kids[2]
		}
	}
	return nil
}

func rootSourceFile(tree *treesitter.Tree, options *treesitter.Node) string {
	value := option(tree, options, ".root_source_file")
	if value == nil {
		return ""
	}
	return pathArgument(tree, value)
}

func pathArgument(tree *treesitter.Tree, value *treesitter.Node) string {
	if value == nil {
		return ""
	}
	args := callArguments(tree, value, "path")
	if len(args) == 1 && tree.Type(args[0]) == "string" {
		return stringContent(tree, args[0])
	}
	return ""
}

type buildScript struct {
	content []byte
	within  string
}

func nearestBuildScript(args language.GenerateArgs, fail common.FailFunc) buildScript {
	dir, pkg, within := args.Dir, args.Rel, ""
	for {
		content, ok := common.ReadReported(fail, languageName, dir, pkg, buildScriptFile)
		if ok {
			return buildScript{content: content, within: within}
		}
		if pkg == "" {
			return buildScript{}
		}
		within = path.Join(path.Base(pkg), within)
		dir, pkg = filepath.Dir(dir), path.Dir(pkg)
		if pkg == "." {
			pkg = ""
		}
	}
}

func declaredModule(args language.GenerateArgs, fail common.FailFunc) module {
	script := nearestBuildScript(args, fail)
	return onlyModuleUnder(addedModules(script.content), script.within)
}

func onlyModuleUnder(modules []module, within string) module {
	var under []module
	for _, m := range modules {
		rest, ok := below(m.root, within)
		if !ok {
			continue
		}
		m.root = rest
		if !slices.Contains(under, m) {
			under = append(under, m)
		}
	}
	if len(under) != 1 {
		return module{}
	}
	return under[0]
}
