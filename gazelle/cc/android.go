package cc

import (
	"maps"
	"slices"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/buildtools/build"
)

const (
	androidPlatform = "@platforms//os:android"
	anyPlatform     = "//conditions:default"
)

func androidAttrs(r *rule.Rule, parsed lexCache, contents map[string][]byte) (entry bool) {
	names := slices.Sorted(maps.Keys(contents))
	libs := make(map[string]bool)
	unguarded := false
	for _, name := range names {
		l := parsed.get(contents[name])
		for _, inc := range l.systems {
			lib, ndk := common.NDKLib(inc.Path)
			if !ndk {
				continue
			}
			if !inc.Guarded {
				unguarded = true
			}
			if lib != "" {
				libs["-l"+lib] = true
			}
		}
		if l.definesAndroidEntry() {
			entry = true
		}
	}
	linkopts := slices.Sorted(maps.Keys(libs))
	switch {
	case unguarded:
		r.SetAttr("target_compatible_with", []string{androidPlatform})
		if len(linkopts) > 0 {
			r.SetAttr("linkopts", linkopts)
		}
	case len(linkopts) > 0:
		r.SetAttr("linkopts", rule.SelectStringListValue{
			androidPlatform:        linkopts,
			anyPlatform:     {},
		})
	}
	return entry
}

func generatedAndroidAttr(attr string, value build.Expr) bool {
	var known []string
	switch attr {
	case "target_compatible_with":
		known = []string{androidPlatform}
	case "linkopts":
		known = []string{androidPlatform, anyPlatform, "-landroid", "-llog"}
	default:
		return false
	}
	generated := true
	build.Walk(value, func(e build.Expr, _ []build.Expr) {
		switch e := e.(type) {
		case *build.StringExpr:
			generated = generated && slices.Contains(known, e.Value)
		case *build.Ident:
			generated = generated && attr == "linkopts" && e.Name == "select"
		case *build.ListExpr, *build.CallExpr, *build.DictExpr, *build.KeyValueExpr:
		default:
			generated = false
		}
	})
	return generated
}
