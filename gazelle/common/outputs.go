package common

import (
	"path"
	"slices"
	"strings"
	"sync"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/buildtools/build"
)

var outputlessKinds = []string{"alias", "config_setting", "exports_files", "filegroup", "licenses", "package", "package_group", "sh_library", "test_suite"}

func declaresOutputs(kind string) bool {
	return slices.Contains(outputlessKinds, kind) || strings.HasSuffix(kind, "_binary") || strings.HasSuffix(kind, "_test")
}

var registeredKinds = sync.OnceValue(func() map[string]bool {
	kinds := make(map[string]bool)
	for _, lang := range RegisteredLanguages() {
		for kind := range lang.Kinds() {
			kinds[kind] = true
		}
	}
	return kinds
})

func MayBeOutput(args language.GenerateArgs, kinds map[string]rule.KindInfo) func(name string) bool {
	known := make(map[string]bool)
	if args.File != nil {
		for _, r := range args.File.Rules {
			for _, name := range append(declaredOutputs(r), r.Name()) {
				known[name] = true
			}
		}
	}
	undeclared := sync.OnceValue(func() *macroOutputs { return undeclaredOutputs(args, kinds) })
	return func(name string) bool {
		return (known[name] || undeclared().mayWrite(name)) && !IsFile(args.Config, path.Join(args.Rel, name))
	}
}

func declaredOutputs(r *rule.Rule) []string {
	outs := r.AttrStrings("outs")
	if out := r.AttrString("out"); out != "" {
		outs = append(outs, out)
	}
	return outs
}

func undeclaredOutputs(args language.GenerateArgs, kinds map[string]rule.KindInfo) *macroOutputs {
	m := &macroOutputs{args: args, kinds: kinds}
	if args.File == nil {
		return m
	}
	calls := make(map[string][]build.Expr)
	in := newStarlarkFile(args.Rel, args.File.File)
	for _, stmt := range args.File.File.Stmt {
		switch s := stmt.(type) {
		case *build.Comprehension:
			m.statement(s, in)
		case *build.CallExpr:
			kind := (&build.Rule{Call: s}).Kind()
			calls[kind] = append(calls[kind], s)
		}
	}
	followed := make(map[string]bool)
	for _, r := range args.File.Rules {
		if followed[r.Kind()] || m.languageKind(r.Kind()) {
			continue
		}
		followed[r.Kind()] = len(calls[r.Kind()]) > 0
		if len(calls[r.Kind()]) == 0 && len(declaredOutputs(r)) == 0 && !declaresOutputs(r.Kind()) {
			m.patterns = append(m.patterns, anyName)
		}
		for _, call := range calls[r.Kind()] {
			m.statement(call, in)
		}
	}
	return m
}
