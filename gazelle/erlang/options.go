package erlang

import (
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/treesitter"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/buildtools/build"
)

const testMacro = "TEST"

func configDirs(rel string) []string {
	return append([]string{rel}, slices.Collect(common.Parents(rel))...)
}

func buildMacros(args language.GenerateArgs) (macros, error) {
	var options macros
	for _, dir := range configDirs(args.Rel) {
		content, err := common.ReadOptional(filepath.Join(args.Config.RepoRoot, filepath.FromSlash(dir), RebarConfig))
		if err != nil {
			return macros{}, err
		}
		options = rebarMacros(options, content)
		if common.Exists(args.Config, path.Join(dir, RebarConfig+".script")) {
			options = macros{rest: unknown}
		}
	}
	return ruleMacros(options, args.File), nil
}

func rebarMacros(options macros, content []byte) macros {
	tree := treesitter.Parse(grammar(), content)
	defer tree.Release()
	if tree.HasError {
		return macros{rest: unknown}
	}
	var sure []*treesitter.Node
	written := 0
	for _, term := range tree.Root.Children() {
		if tree.Type(term) != "tuple" || firstAtom(tree, term) != "erl_opts" {
			continue
		}
		written++
		if list := tree.FirstChild(term, "list"); list != nil {
			sure = append(sure, list.Children()...)
		} else {
			return macros{rest: unknown}
		}
	}
	if written > 1 {
		sure = nil
	}
	tree.Walk(tree.Root, func(n *treesitter.Node) bool {
		if name, _ := optionMacro(tree, n); name != "" && options.get(name) != on {
			options = options.with(name, unknown)
		}
		return true
	})
	for _, item := range sure {
		if name, kind := optionMacro(tree, item); kind == "d" {
			options = options.with(name, on)
		}
	}
	for _, item := range sure {
		if name, kind := optionMacro(tree, item); kind == "u" {
			options = options.with(name, unknown)
		}
	}
	return options
}

func optionMacro(tree *treesitter.Tree, n *treesitter.Node) (name, kind string) {
	if tree.Type(n) != "tuple" {
		return "", ""
	}
	kind = firstAtom(tree, n)
	if kind != "d" && kind != "u" && kind != "platform_define" {
		return "", ""
	}
	skipped := false
	for _, c := range n.Children() {
		if tree.Type(c) != "atom" {
			continue
		}
		if skipped {
			return atomText(tree.Text(c)), kind
		}
		skipped = true
	}
	return "", ""
}

func ruleMacros(options macros, file *rule.File) macros {
	if file == nil {
		return options
	}
	apps := 0
	for _, r := range file.Rules {
		if r.Kind() == AppKind {
			apps++
		}
	}
	for _, r := range file.Rules {
		attr := r.Attr("erlc_opts")
		if attr == nil || r.Kind() != AppKind && r.Kind() != TestKind {
			continue
		}
		list, literal := attr.(*build.ListExpr)
		values := common.ListStrings(attr)
		if !literal || len(values) != len(list.List) {
			return macros{rest: unknown}
		}
		for _, value := range values {
			opt := value.Value
			switch {
			case strings.HasPrefix(opt, "-D"):
				name, _, _ := strings.Cut(opt[2:], "=")
				if r.Kind() == AppKind && apps == 1 {
					options = options.with(name, on)
				} else if options.get(name) != on {
					options = options.with(name, unknown)
				}
			case strings.HasPrefix(opt, "-U"):
				options = options.with(opt[2:], unknown)
			case strings.HasPrefix(opt, "+{"):
				return macros{rest: unknown}
			}
		}
	}
	return options
}
