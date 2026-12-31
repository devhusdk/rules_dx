package common

import (
	"maps"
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

var registeredKinds = sync.OnceValue(func() map[string]rule.KindInfo {
	kinds := make(map[string]rule.KindInfo)
	for _, lang := range RegisteredLanguages() {
		maps.Copy(kinds, lang.Kinds())
	}
	return kinds
})

func MayBeOutput(args language.GenerateArgs, kinds map[string]rule.KindInfo) func(name string) bool {
	known := sync.OnceValue(func() map[string]bool {
		if args.File == nil {
			return nil
		}
		defer UnmapMacros(args.Config, args.File, kinds)()
		known := packageOutputs(args, args.File.Rules)
		for _, r := range args.File.Rules {
			known[r.Name()] = true
		}
		return known
	})
	undeclared := sync.OnceValue(func() *macroOutputs { return undeclaredOutputs(args, kinds) })
	return func(name string) bool {
		return (known()[name] || undeclared().mayWrite(name)) && !IsFile(args.Config, path.Join(args.Rel, name))
	}
}

func unknownWriter(args language.GenerateArgs, kinds map[string]rule.KindInfo) func(name string) bool {
	computed := args.File != nil && slices.ContainsFunc(args.File.Rules, computesOutputs)
	undeclared := sync.OnceValue(func() *macroOutputs { return undeclaredOutputs(args, kinds) })
	return func(name string) bool {
		writers := undeclared()
		return (computed || writers.hasUnknown()) && !writers.namesByPattern(name)
	}
}

func computesOutputs(r *rule.Rule) bool {
	outs, ok := r.Attr("outs").(*build.ListExpr)
	return ok && slices.ContainsFunc(outs.List, computedItem)
}

func packageOutputs(args language.GenerateArgs, rules []*rule.Rule) map[string]bool {
	declared := RuleOutputs(rules...)
	outputs := maps.Clone(declared)
	for _, r := range rules {
		if !slices.Contains(typescriptKinds, r.Kind()) {
			continue
		}
		for _, src := range LocalSources(args.File, r, "srcs") {
			if !declared[src] && !IsFile(args.Config, path.Join(args.Rel, src)) {
				continue
			}
			for _, name := range compiledNames(src) {
				outputs[name] = true
			}
		}
	}
	return outputs
}

func declaredOutputs(r *rule.Rule) []string {
	outs := r.AttrStrings("outs")
	if out := r.AttrString("out"); out != "" {
		outs = append(outs, out)
	}
	return outs
}

func GeneratedSources(file *rule.File, r *rule.Rule, attr string) []string {
	var written []string
	for _, src := range LocalSources(file, r, attr) {
		for _, other := range file.Rules {
			if outs := declaredOutputs(other); other.Name() == src {
				written = append(written, outs...)
			} else if slices.Contains(outs, src) {
				written = append(written, src)
			}
		}
	}
	return written
}

func undeclaredOutputs(args language.GenerateArgs, kinds map[string]rule.KindInfo) *macroOutputs {
	args.Config = withFolderKinds(args.Config, args.Rel)
	m := &macroOutputs{starlarkReader: starlarkReader{args, kinds}}
	if args.File == nil {
		return m
	}
	rules := make(map[int]*rule.Rule)
	for _, r := range args.File.Rules {
		rules[r.Index()] = r
	}
	in := newStarlarkFile(args.Rel, args.File.File)
	for i, stmt := range args.File.File.Stmt {
		switch s := stmt.(type) {
		case *build.Comprehension:
			m.statement(s, in)
		case *build.CallExpr:
			r, written := rules[i], (&build.Rule{Call: s}).Kind()
			_, kept := keptMacros(args.Config)[written]
			if r == nil || !kept && m.languageKind(r.Kind()) {
				continue
			}
			if kept || !m.languageKind(written) {
				m.statement(s, in)
			} else if len(declaredOutputs(r)) == 0 && !declaresOutputs(r.Kind()) {
				m.patterns = append(m.patterns, anyName)
			}
		}
	}
	return m
}
