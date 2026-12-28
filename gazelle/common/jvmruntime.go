package common

import (
	"slices"
	"strings"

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
			labels, _ := src.imported(manifest.labels(src.Repo, manifest.runtimeTargets(dir, test)), "")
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
	known := runtimeLabels(c, rel, true)
	rest := *list
	rest.List = slices.DeleteFunc(slices.Clone(list.List), func(item build.Expr) bool {
		text, plain := item.(*build.StringExpr)
		return plain && slices.Contains(known, text.Value)
	})
	return &rest
}

func addRuntimeLabels(args language.GenerateArgs, r *rule.Rule, test bool) {
	labels := runtimeLabels(args.Config, args.Rel, test)
	if len(labels) == 0 {
		return
	}
	if old := writtenRule(args, r); test && old != nil && old.Attr(runtimeDepsAttr) != nil {
		appendLabels(old, labels)
		return
	}
	r.SetAttr(runtimeDepsAttr, UnionStrings(r.AttrStrings(runtimeDepsAttr), labels))
}
