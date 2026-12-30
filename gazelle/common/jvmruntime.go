package common

import (
	"fmt"
	"maps"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/buildtools/build"
)

const (
	runtimeBundle     = "runtime"
	testRuntimeBundle = "testRuntime"
)

func bundleSuffix(dir string) string {
	if dir == "" {
		return ""
	}
	return "-" + strings.Map(func(r rune) rune {
		if r < 0x80 && (r >= 'a' && r <= 'z' || r >= 'A' && r <= 'Z' || r >= '0' && r <= '9') {
			return r
		}
		return '-'
	}, dir)
}

func (m *mavenManifest) runtimeTargets(dir string, test bool) []string {
	for {
		suffix := bundleSuffix(dir)
		main, hasMain := m.bundles[runtimeBundle+suffix]
		extra, hasExtra := m.bundles[testRuntimeBundle+suffix]
		if hasMain || hasExtra {
			if !test {
				return main
			}
			return slices.Concat(main, extra)
		}
		if dir == "" {
			return nil
		}
		dir = parentDir(dir)
	}
}

func dirWithin(base, rel string) (string, bool) {
	if base == "" || base == rel {
		return strings.TrimPrefix(rel, base), true
	}
	return strings.CutPrefix(rel, base+"/")
}

func runtimeLabels(c *config.Config, rel string, test bool) []string {
	return catalogLabels(c, rel, func(m *mavenManifest, dir string) []string { return m.runtimeTargets(dir, test) })
}

func librariesBesideBundles(c *config.Config, rel string) []string {
	return catalogLabels(c, rel, func(m *mavenManifest, dir string) []string {
		if len(m.runtimeTargets(dir, true)) == 0 {
			return nil
		}
		return slices.Sorted(maps.Keys(m.listed))
	})
}

func catalogLabels(c *config.Config, rel string, targets func(m *mavenManifest, dir string) []string) []string {
	order, _ := sourcesFor(c, "maven")
	var out []string
	for _, sources := range order.groups {
		for _, src := range sources {
			manifest, ok := src.Manifest.(*mavenManifest)
			if !ok {
				continue
			}
			dir, within := dirWithin(parentDir(src.Path), rel)
			if !within {
				continue
			}
			labels, _ := src.imported(manifest.labels(src.Repo, "", targets(manifest, dir)), "")
			for _, l := range labels {
				out = append(out, l.String())
			}
		}
	}
	return UnionStrings(out, nil)
}

func withoutRuntimeLabels(c *config.Config, rel string, value build.Expr) build.Expr {
	list, literal := value.(*build.ListExpr)
	if !literal {
		return value
	}
	known := librariesBesideBundles(c, rel)
	rest := *list
	rest.List = slices.DeleteFunc(slices.Clone(list.List), func(item build.Expr) bool {
		text, plain := item.(*build.StringExpr)
		return plain && (slices.Contains(known, text.Value) || scannedByBinary(c, rel, text.Value))
	})
	return &rest
}

func keepWrittenLibraries(args language.GenerateArgs, r, old *rule.Rule) {
	known := librariesBesideBundles(args.Config, args.Rel)
	written := slices.DeleteFunc(old.AttrStrings(runtimeDepsAttr), func(l string) bool { return !slices.Contains(known, l) })
	if len(written) > 0 {
		r.SetAttr(runtimeDepsAttr, UnionStrings(r.AttrStrings(runtimeDepsAttr), written))
	}
}

func lockLacks(c *config.Config, value string) bool {
	written, err := label.Parse(value)
	if err != nil || written.Repo == "" || written.Pkg != "" {
		return false
	}
	order, _ := sourcesFor(c, "maven")
	lacking := false
	for _, src := range slices.Concat(order.groups...) {
		manifest, ok := src.Manifest.(*mavenManifest)
		if !ok || manifest.locked == nil {
			continue
		}
		apparent, _ := src.imported([]label.Label{label.New(src.Repo, "", written.Name)}, "")
		if len(apparent) != 1 || apparent[0].Repo != written.Repo {
			continue
		}
		if manifest.locked[written.Name] {
			return false
		}
		lacking = true
	}
	return lacking
}

func failUnlockedRuntimeDeps(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep Reporter) {
	if args.File == nil {
		return
	}
	buildFile := BuildFilePath(args.Config, args.Rel)
	for _, r := range args.File.Rules {
		if _, owned := kinds[r.Kind()]; !owned || r.ShouldKeep() || KeptAttr(r, runtimeDepsAttr) {
			continue
		}
		list, literal := r.Attr(runtimeDepsAttr).(*build.ListExpr)
		if !literal {
			continue
		}
		for _, item := range list.List {
			text, plain := item.(*build.StringExpr)
			if plain && !rule.ShouldKeep(item) && lockLacks(args.Config, text.Value) {
				rep.Fail(InPackage(args.Rel), "%s %q in %s: runtime_deps has %s, which the maven lock file does not have; delete the line, or add the library back to the version catalog", r.Kind(), r.Name(), buildFile, text.Value)
			}
		}
	}
}

func addRuntimeLabels(args language.GenerateArgs, r *rule.Rule, test bool) {
	old := writtenRule(args, r)
	if !test && old != nil {
		keepWrittenLibraries(args, r, old)
	}
	labels := runtimeLabels(args.Config, args.Rel, test)
	if len(labels) == 0 {
		return
	}
	noticeRuntimeLabels(args, r, old, labels, test)
	if test && (old == nil || !KeptAttr(old, runtimeDepsAttr)) {
		compileAgainst(r, labels)
	}
	if test && old != nil && old.Attr(runtimeDepsAttr) != nil {
		appendLabels(old, labels)
		return
	}
	r.SetAttr(runtimeDepsAttr, UnionStrings(r.AttrStrings(runtimeDepsAttr), labels))
}

func compileAgainst(r *rule.Rule, labels []string) {
	WhenResolved(r, func(*config.Config) {
		r.SetAttr("deps", UnionStrings(r.AttrStrings("deps"), labels))
	})
}

func noticeRuntimeLabels(args language.GenerateArgs, r, old *rule.Rule, labels []string, test bool) {
	var written []string
	attrs := runtimeDepsAttr
	if old != nil {
		written = old.AttrStrings(runtimeDepsAttr)
	}
	if test {
		attrs = runtimeDepsAttr + " and deps"
		if old != nil {
			compiled := old.AttrStrings("deps")
			written = slices.DeleteFunc(written, func(l string) bool { return !slices.Contains(compiled, l) })
		}
	}
	added := slices.DeleteFunc(slices.Clone(labels), func(l string) bool { return slices.Contains(written, l) })
	if len(added) == 0 {
		return
	}
	buildFile := BuildFilePath(args.Config, args.Rel)
	depNotices.add(BuildNotice{Path: buildFile, Message: fmt.Sprintf(
		"%s %q in %s: added %s to %s from the %s and %s bundles of the version catalog",
		r.Kind(), r.Name(), buildFile, strings.Join(added, ", "), attrs, runtimeBundle, testRuntimeBundle,
	)})
}

var jvmLibraryKinds = []string{JavaLibraryKind, "java_test", "kotlin_library", "kotlin_test", "scala_library", "scala_test"}

func generatedRuntimeDeps(args language.GenerateArgs, r *rule.Rule, value build.Expr) bool {
	list, literal := value.(*build.ListExpr)
	if !literal {
		return false
	}
	runner := r.AttrString(runnerAttr)
	external := strings.HasSuffix(r.Kind(), "_test") && (runner == sbtRunnerName || runner == junitPlatform)
	known := UnionStrings(runtimeLabels(args.Config, args.Rel, false), runtimeLabels(args.Config, args.Rel, true))
	return !slices.ContainsFunc(list.List, func(item build.Expr) bool {
		written, text := item.(*build.StringExpr)
		if !text || rule.ShouldKeep(item) {
			return true
		}
		return !slices.Contains(known, written.Value) && !(external && strings.HasPrefix(written.Value, "@maven//")) && !strings.HasSuffix(written.Value, ":"+ResourceFiles)
	})
}
