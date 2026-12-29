package common

import (
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
)

const testClassAttr = "test_class"

type TestSpec struct {
	Kind       string
	AltKinds   []string
	IsSource   func(name string) bool
	HoldsTests func(name string) bool
	Name       func(src string) (string, error)
	Make       func(name, src string, content []byte, parsed ParsedSource) (*rule.Rule, error)
	IsImplicit func(imp string) bool
	Generated  func(r *rule.Rule) bool
	Primary    func(r *rule.Rule) string
	Imports    func(src string, parsed ParsedSource) []string

	benchKind string

	PackageNames []string

	globals     map[string]ParsedSource
	DepsRunners []string
}

func (t *TestSpec) scope(parsed ParsedSource) ImportScope {
	scope := parsed.ImportScope
	if parsed.Package != "" && len(t.PackageNames) > 0 {
		scope.Unqualified = append(slices.Clone(scope.Unqualified), Unqualified{Packages: []string{parsed.Package}, Names: t.PackageNames})
	}
	return scope
}

func (t *TestSpec) addBenchmarks(kind string) {
	t.benchKind = kind
	t.AltKinds = append(slices.Clone(t.AltKinds), kind)
	makeTest, imports := t.Make, t.Imports
	t.Make = func(name, src string, content []byte, parsed ParsedSource) (*rule.Rule, error) {
		if !parsed.Benchmarks {
			if makeTest != nil {
				return makeTest(name, src, content, parsed)
			}
			r := rule.NewRule(t.Kind, name)
			r.SetAttr("srcs", []string{src})
			return r, nil
		}
		r := rule.NewRule(kind, name)
		r.SetAttr("srcs", []string{src})
		return r, nil
	}
	t.Imports = func(src string, parsed ParsedSource) []string {
		names := parsed.Imports
		if imports != nil {
			names = imports(src, parsed)
		}
		if parsed.Benchmarks {
			names = slices.DeleteFunc(slices.Clone(names), isJMHImport)
		}
		return names
	}
}

func (t *TestSpec) makeRule(name, src string, content []byte, parsed ParsedSource) (*rule.Rule, error) {
	if t.Make != nil {
		return t.Make(name, src, content, parsed)
	}
	r := rule.NewRule(t.Kind, name)
	r.SetAttr("srcs", []string{src})
	return r, nil
}

func (t *TestSpec) imports(src string, parsed ParsedSource) []string {
	if t.Imports == nil {
		return parsed.Imports
	}
	return t.Imports(src, parsed)
}

func (t *TestSpec) generatedKind(kind string) bool {
	return kind == t.Kind || slices.Contains(t.AltKinds, kind)
}

func isTestKind(t *TestSpec, kind string) bool {
	return t.generatedKind(kind) || strings.HasSuffix(kind, "_test")
}

func isLocalTestSrc(src string) bool {
	return src != "" && !strings.HasPrefix(src, "/") && !strings.ContainsAny(src, ":\\@")
}

func (t *TestSpec) generatedTest(r *rule.Rule) bool {
	if !t.generatedKind(r.Kind()) {
		return false
	}
	if t.Generated != nil {
		return t.Generated(r)
	}
	srcs := r.AttrStrings("srcs")
	if r.Attr("srcs") == nil {
		srcs = []string{r.AttrString("main")}
	}
	srcs = withoutGlobals(srcs, t.globals)
	if t.Primary != nil {
		if primary := t.Primary(r); primary != "" {
			srcs = []string{primary}
		}
	}
	if len(srcs) != 1 || srcs[0] == "" || strings.ContainsAny(srcs[0], ":\\@") || !t.IsSource(srcs[0]) {
		return false
	}
	name, err := t.Name(srcs[0])
	return err == nil && name == r.Name()
}

func generatedTestNames(file *rule.File, t *TestSpec) map[string]bool {
	names := make(map[string]bool)
	if file == nil || t == nil {
		return names
	}
	for _, r := range file.Rules {
		if t.generatedTest(r) {
			names[r.Name()] = true
		}
	}
	return names
}

func testsWithoutSources(file *rule.File, t *TestSpec) map[string]bool {
	names := make(map[string]bool)
	if file == nil {
		return names
	}
	for _, r := range file.Rules {
		if t.generatedKind(r.Kind()) && r.Attr("srcs") == nil && r.Attr("main") == nil && r.Attr("deps") != nil {
			names[r.Name()] = true
		}
	}
	return names
}

func testOwners(args language.GenerateArgs, owners *Owners, t *TestSpec, tests []string) map[string]bool {
	generated := generatedTestNames(args.File, t)
	owned := owners.Where(func(o Owner) bool {
		return o.Ours() && (o.Attr == "srcs" || o.Attr == "main") && isTestKind(t, o.Kind) && !generated[o.Name]
	})
	unread := slices.ContainsFunc(owners.unread, func(o Owner) bool { return o.Kind == t.Kind })
	for _, r := range args.OtherGen {
		if isTestKind(t, r.Kind()) && !t.generatedTest(r) {
			srcs := LocalSources(args.File, r, "srcs")
			unread = unread || r.Kind() == t.Kind && r.Attr("srcs") != nil && len(srcs) == 0
			for _, src := range srcs {
				owned[src] = true
			}
		}
	}
	linked := testsWithoutSources(args.File, t)
	for _, src := range tests {
		name, err := t.Name(src)
		owned[src] = owned[src] || unread || err == nil && linked[name] &&
			slices.ContainsFunc(owners.Of(src), func(o Owner) bool { return o.Ours() && o.Attr == "srcs" && !isTestKind(t, o.Kind) })
	}
	return owned
}

func runFromDeps(args language.GenerateArgs, spec SingleDirSpec, owners *Owners, test *rule.Rule, src string) bool {
	if args.File == nil || slices.ContainsFunc(args.File.Rules, func(r *rule.Rule) bool { return r.Name() == test.Name() }) {
		return false
	}
	return slices.ContainsFunc(owners.Of(src), func(o Owner) bool {
		if !o.Ours() || o.Kind != spec.LibraryKind {
			return false
		}
		library := label.New("", args.Rel, o.Name)
		return slices.ContainsFunc(args.File.Rules, func(r *rule.Rule) bool {
			return slices.Contains(spec.Tests.DepsRunners, r.Kind()) &&
				slices.ContainsFunc(r.AttrStrings("deps"), func(dep string) bool { return CanonicalLabel(library, dep) == library })
		})
	})
}

func runElsewhere(args language.GenerateArgs, spec SingleDirSpec, owners *Owners, test *rule.Rule, src string) bool {
	if runFromDeps(args, spec, owners, test, src) {
		return true
	}
	class := test.AttrString(testClassAttr)
	return class != "" && args.File != nil &&
		slices.ContainsFunc(owners.Of(src), func(o Owner) bool { return o.Ours() && o.Kind == spec.LibraryKind }) &&
		slices.ContainsFunc(args.File.Rules, func(r *rule.Rule) bool {
			return isTestKind(spec.Tests, r.Kind()) && r.Name() != test.Name() && r.AttrString(testClassAttr) == class
		})
}

func ownsGeneratedTest(args language.GenerateArgs, kinds map[string]rule.KindInfo, t *TestSpec) func(*rule.Rule) bool {
	if t == nil {
		return nil
	}
	entries := NewEntries(args, kinds)
	return func(r *rule.Rule) bool {
		if !t.generatedKind(r.Kind()) {
			return true
		}
		return t.generatedTest(r) && (r.Attr("srcs") != nil || entries.Unedited(r))
	}
}
