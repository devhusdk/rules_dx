package zig

import (
	"fmt"
	"maps"
	"path"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/treesitter"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/buildtools/build"
)

const buildOptionsAttr = "build_options"

type addedOption struct {
	name        string
	declaration string
}

type optionsStep struct {
	options []addedOption
}

type attachment struct {
	root       string
	importName string
	step       *optionsStep
}

type rootOptions struct {
	declarations map[string][]string
	unread       []string
}

type optionsReader struct {
	tree     *treesitter.Tree
	steps    map[string]*optionsStep
	modules  map[string]string
	compiles map[string]string
	defaults map[string]string
	attached []attachment
}

func setBuildOptions(args language.GenerateArgs, r *rule.Rule, found rootOptions, imports any) any {
	existing := common.ExistingRule(args.File, r.Kind(), r.Name())
	written := existing != nil && existing.Attr(buildOptionsAttr) != nil
	var provided []string
	if written {
		if dict, ok := existing.Attr(buildOptionsAttr).(*build.DictExpr); ok {
			for _, entry := range dict.List {
				if key, isString := entry.Key.(*build.StringExpr); isString {
					provided = append(provided, key.Value)
				}
			}
		}
	} else if len(found.declarations) > 0 {
		r.SetAttr(buildOptionsAttr, found.declarations)
		provided = slices.Collect(maps.Keys(found.declarations))
		for _, name := range found.unread {
			common.NoticeSkippedFile(path.Join(args.Rel, r.AttrString("main")), fmt.Sprintf("build.zig gives option %q no constant value; declare it in build_options of %q", name, r.Name()))
		}
	}
	names, ok := common.UnwrapImportSet(imports)
	if !ok || len(provided) == 0 {
		return imports
	}
	return common.WrapImportSet(slices.DeleteFunc(slices.Clone(names), func(name string) bool { return slices.Contains(provided, name) }))
}

func buildOptions(src []byte, within string) map[string]rootOptions {
	tree := treesitter.Parse(grammar(), common.StripBOM(src))
	defer tree.Release()
	if tree.Root == nil {
		return nil
	}
	reader := optionsReader{
		tree:     tree,
		steps:    make(map[string]*optionsStep),
		modules:  make(map[string]string),
		compiles: make(map[string]string),
		defaults: make(map[string]string),
	}
	tree.Walk(tree.Root, func(n *treesitter.Node) bool {
		switch tree.Type(n) {
		case "variable_declaration":
			reader.declare(n)
		case "call_expression":
			reader.call(n)
		}
		return true
	})
	return reader.byRoot(within)
}

func (o *optionsReader) declare(n *treesitter.Node) {
	var name string
	var value *treesitter.Node
	assigned := false
	for _, c := range n.Children() {
		switch kind := o.tree.Type(c); {
		case kind == "identifier" && name == "":
			name = o.tree.Text(c)
		case kind == "=":
			assigned = true
		case assigned && value == nil:
			value = c
		}
	}
	if name == "" || value == nil {
		return
	}
	delete(o.steps, name)
	delete(o.modules, name)
	delete(o.compiles, name)
	delete(o.defaults, name)
	if args := callArguments(o.tree, value, "addOptions"); args != nil || o.callsWithNothing(value, "addOptions") {
		o.steps[name] = &optionsStep{}
		return
	}
	if root := o.moduleRoot(value); root != "" {
		o.modules[name] = root
		return
	}
	for _, method := range []string{"addExecutable", "addLibrary"} {
		if args := callArguments(o.tree, value, method); len(args) == 1 {
			if linked := option(o.tree, args[0], ".root_module"); linked != nil {
				if root := o.moduleRoot(linked); root != "" {
					o.compiles[name] = root
				}
			}
			return
		}
	}
	if literal, ok := o.constant(value); ok {
		o.defaults[name] = literal
	}
}

func (o *optionsReader) callsWithNothing(n *treesitter.Node, method string) bool {
	if o.tree.Type(n) != "call_expression" || len(callArguments(o.tree, n, method)) != 0 {
		return false
	}
	callee := o.tree.FirstChild(n, "field_expression")
	return callee != nil && strings.HasSuffix(o.tree.Text(callee), "."+method)
}

func (o *optionsReader) moduleRoot(value *treesitter.Node) string {
	if o.tree.Type(value) == "identifier" {
		return o.modules[o.tree.Text(value)]
	}
	var options *treesitter.Node
	if args := callArguments(o.tree, value, "addModule"); len(args) == 2 {
		options = args[1]
	}
	if args := callArguments(o.tree, value, "createModule"); len(args) == 1 {
		options = args[0]
	}
	if options == nil {
		return ""
	}
	if root := rootSourceFile(o.tree, options); root != "" {
		return path.Clean(root)
	}
	return ""
}

func (o *optionsReader) call(n *treesitter.Node) {
	callee := o.tree.FirstChild(n, "field_expression")
	if callee == nil {
		return
	}
	parts := callee.Children()
	if len(parts) != 3 {
		return
	}
	receiver, method := parts[0], o.tree.Text(parts[2])
	switch method {
	case "addOption":
		step := o.steps[o.tree.Text(receiver)]
		args := callArguments(o.tree, n, method)
		if step == nil || len(args) != 3 || o.tree.Type(args[1]) != "string" {
			return
		}
		name := stringContent(o.tree, args[1])
		added := addedOption{name: name}
		if value, ok := o.constant(args[2]); ok && o.builtin(args[0]) {
			added.declaration = name + ": " + o.tree.Text(args[0]) + " = " + value
		}
		step.options = append(step.options, added)
	case "addOptions":
		args := callArguments(o.tree, n, method)
		if len(args) != 2 || o.tree.Type(args[0]) != "string" {
			return
		}
		step := o.steps[o.tree.Text(args[1])]
		root := o.rootOf(receiver)
		if step != nil && root != "" {
			o.attached = append(o.attached, attachment{root: root, importName: stringContent(o.tree, args[0]), step: step})
		}
	}
}

func (o *optionsReader) rootOf(receiver *treesitter.Node) string {
	if o.tree.Type(receiver) == "identifier" {
		return o.modules[o.tree.Text(receiver)]
	}
	if o.tree.Type(receiver) != "field_expression" {
		return ""
	}
	parts := receiver.Children()
	if len(parts) != 3 || o.tree.Text(parts[2]) != "root_module" {
		return ""
	}
	return o.compiles[o.tree.Text(parts[0])]
}

func (o *optionsReader) builtin(kind *treesitter.Node) bool {
	switch o.tree.Type(kind) {
	case "builtin_type":
		return true
	case "slice_type":
		return o.tree.Text(kind) == "[]const u8"
	case "nullable_type":
		parts := kind.Children()
		return len(parts) == 2 && o.builtin(parts[1])
	}
	return false
}

func (o *optionsReader) constant(value *treesitter.Node) (string, bool) {
	switch o.tree.Type(value) {
	case "boolean", "integer", "float", "string", "null":
		return o.tree.Text(value), true
	case "unary_expression":
		parts := value.Children()
		if len(parts) != 2 || o.tree.Text(parts[0]) != "-" {
			return "", false
		}
		number, ok := o.constant(parts[1])
		return "-" + number, ok
	case "identifier":
		literal, ok := o.defaults[o.tree.Text(value)]
		return literal, ok
	case "binary_expression":
		parts := value.Children()
		if len(parts) != 3 || o.tree.Type(parts[1]) != "orelse" || len(callArguments(o.tree, parts[0], "option")) != 3 {
			return "", false
		}
		return o.constant(parts[2])
	case "call_expression":
		if len(callArguments(o.tree, value, "option")) == 3 {
			return "null", true
		}
	}
	return "", false
}

func (o *optionsReader) byRoot(within string) map[string]rootOptions {
	roots := make(map[string]rootOptions)
	for _, a := range o.attached {
		root, ok := below(a.root, within)
		if !ok {
			continue
		}
		found := roots[root]
		if found.declarations == nil {
			found.declarations = make(map[string][]string)
		}
		declarations := found.declarations[a.importName]
		if declarations == nil {
			declarations = []string{}
		}
		for _, added := range a.step.options {
			declarations = slices.DeleteFunc(declarations, func(d string) bool { return strings.HasPrefix(d, added.name+":") })
			if added.declaration == "" {
				found.unread = append(found.unread, a.importName+"."+added.name)
				continue
			}
			declarations = append(declarations, added.declaration)
		}
		found.declarations[a.importName] = declarations
		roots[root] = found
	}
	return roots
}
