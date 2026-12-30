package kotlin

import (
	"errors"
	"io/fs"
	"log"
	"os"
	"path"
	"path/filepath"
	"regexp"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/treesitter"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/buildtools/build"
)

var (
	optInCall    = regexp.MustCompile(`(^|\.)optIn(\.(add|addAll|set))?$`)
	optInMarker  = regexp.MustCompile(`"([A-Za-z_]\w*(?:\.[A-Za-z_]\w*)+)"`)
	optInFlag    = regexp.MustCompile(`"-(?:X)?opt-in=([\w.]+)"`)
	scriptedWord = regexp.MustCompile(`\w+`)
)

const nativeInterop = "kotlinx.cinterop."

type scriptOptIns struct{ main, test []string }

func optIns(c *config.Config, rel string, test bool) []string {
	dirs := strings.Split(rel, "/")
	if at := slices.Index(dirs, "src"); at >= 0 {
		test = test || slices.ContainsFunc(dirs[at+1:], namesTests)
		dirs = dirs[:at]
	}
	module := path.Join(dirs...)
	found := common.Cached(c, "kotlin_opt_ins", module, func() scriptOptIns {
		script := path.Join(module, gradleKotlinScript)
		content, err := os.ReadFile(filepath.Join(c.RepoRoot, filepath.FromSlash(script)))
		if errors.Is(err, fs.ErrNotExist) {
			return scriptOptIns{}
		}
		if err != nil {
			log.Fatalf("kotlin: read %s: %v", script, err)
		}
		return declaredOptIns(content)
	})
	if test {
		return found.test
	}
	return found.main
}

func declaredByScript(args language.GenerateArgs, r *rule.Rule, value build.Expr) bool {
	list, literal := value.(*build.ListExpr)
	if !literal {
		return false
	}
	declared := optIns(args.Config, args.Rel, r.Kind() == TestKind)
	return !slices.ContainsFunc(list.List, func(item build.Expr) bool {
		text, quoted := item.(*build.StringExpr)
		return !quoted || !slices.Contains(declared, text.Value)
	})
}

func namesTests(word string) bool { return word == "test" || strings.HasSuffix(word, "Test") }

func declaredOptIns(script []byte) scriptOptIns {
	tree := treesitter.Parse(grammar(), script)
	defer tree.Release()
	if tree.Root == nil {
		return scriptOptIns{}
	}
	var found scriptOptIns
	add := func(markers [][]string, testOnly bool) {
		for _, match := range markers {
			if strings.HasPrefix(match[1], nativeInterop) {
				continue
			}
			found.test = append(found.test, match[1])
			if !testOnly {
				found.main = append(found.main, match[1])
			}
		}
	}
	var visit func(n *treesitter.Node, testOnly bool)
	visit = func(n *treesitter.Node, testOnly bool) {
		var header []string
		switch tree.Type(n) {
		case "call_expression":
			var function, arguments string
			for _, child := range n.Children() {
				if tree.Type(child) != "call_suffix" {
					function += tree.Text(child)
				} else if values := tree.FirstChild(child, "value_arguments"); values != nil {
					arguments += tree.Text(values)
				}
			}
			if optInCall.MatchString(function) {
				add(optInMarker.FindAllStringSubmatch(arguments, -1), testOnly)
			}
			header = scriptedWord.FindAllString(function+arguments, -1)
		case "property_declaration":
			header = []string{declarationName(tree, n)}
		case "string_literal":
			add(optInFlag.FindAllStringSubmatch(tree.Text(n), -1), testOnly)
		case "line_comment", "multiline_comment":
			return
		}
		if slices.ContainsFunc(header, unbuilt) {
			return
		}
		testOnly = testOnly || slices.ContainsFunc(header, namesTests)
		for _, child := range n.Children() {
			visit(child, testOnly)
		}
	}
	visit(tree.Root, false)
	slices.Sort(found.main)
	slices.Sort(found.test)
	return scriptOptIns{main: slices.Compact(found.main), test: slices.Compact(found.test)}
}
