package rust

import (
	"maps"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"

	"github.com/devhusdk/rules_dx/gazelle/common"
)

const (
	devVariantSuffix = "_dev_features"
	devVariantAttr   = "rust_dev_variant"
	testonlyAttr     = "testonly"
)

func isDevVariant(r *rule.Rule) bool {
	return isLibraryKind(r.Kind()) && r.AttrBool(testonlyAttr) && strings.HasSuffix(r.Name(), devVariantSuffix)
}

func devVariantOf(lib *rule.Rule, features []string) *rule.Rule {
	v := rule.NewRule(lib.Kind(), lib.Name()+devVariantSuffix)
	for _, key := range lib.AttrKeys() {
		if key != "name" {
			v.SetAttr(key, lib.Attr(key))
		}
	}
	for _, key := range lib.PrivateAttrKeys() {
		if key != derivedNameAttr {
			v.SetPrivateAttr(key, lib.PrivateAttr(key))
		}
	}
	v.SetPrivateAttr(devVariantAttr, true)
	v.SetAttr(testonlyAttr, true)
	if len(features) > 0 {
		v.SetAttr("crate_features", features)
	}
	return v
}

type devLibrary struct {
	name     string
	setCargo func(*rule.Rule)
}

func (l *rustLang) addDevVariants(pkg string, result *language.GenerateResult, libs []devLibrary, features []string) {
	for _, dev := range libs {
		name := dev.name
		i := slices.IndexFunc(result.Gen, func(r *rule.Rule) bool { return isLibraryKind(r.Kind()) && r.Name() == name })
		if i < 0 {
			continue
		}
		lib := result.Gen[i]
		variant := devVariantOf(lib, features)
		dev.setCargo(variant)
		for _, t := range result.Gen {
			if t.Kind() != testKind || unitTestOf(t) != lib.Name() {
				continue
			}
			t.SetPrivateAttr(unitTestOfAttr, variant.Name())
			if t.Attr("crate") != nil {
				t.SetAttr("crate", ":"+variant.Name())
			}
		}
		result.Gen = append(result.Gen, variant)
		result.Imports = append(result.Imports, result.Imports[i])
		if l.devVariants == nil {
			l.devVariants = make(map[label.Label]string)
		}
		l.devVariants[label.New("", pkg, lib.Name())] = variant.Name()
	}
}

func (l *rustLang) linksDevVariants(r *rule.Rule) bool {
	return len(l.devVariants) > 0 && (r.Kind() == testKind || r.PrivateAttr(devVariantAttr) != nil)
}

func (l *rustLang) devVariantLabel(from label.Label, dep string) string {
	target := common.CanonicalLabel(from, dep)
	name, ok := l.devVariants[label.New("", target.Pkg, target.Name)]
	if !ok || target.Repo != "" {
		return dep
	}
	return label.New("", target.Pkg, name).Rel(from.Repo, from.Pkg).String()
}

func (l *rustLang) useDevVariants(from label.Label, sets ...map[string]bool) {
	for _, set := range sets {
		for _, dep := range slices.Collect(maps.Keys(set)) {
			if variant := l.devVariantLabel(from, dep); variant != dep {
				delete(set, dep)
				set[variant] = true
			}
		}
	}
}

func staleDevVariants(f *rule.File, gen []*rule.Rule) []*rule.Rule {
	if f == nil {
		return nil
	}
	generated := ruleKeys(gen)
	var stale []*rule.Rule
	for _, r := range f.Rules {
		if isDevVariant(r) && !generated[ruleKey(r)] {
			stale = append(stale, rule.NewRule(r.Kind(), r.Name()))
		}
	}
	return stale
}

func replaceDevVariantDeps(f *rule.File, result language.GenerateResult) {
	if f == nil {
		return
	}
	for i, raw := range result.Imports {
		current, ok := raw.(targetImports)
		old := matchingRule(f.Rules, result.Gen[i])
		if !ok || old == nil {
			continue
		}
		for _, item := range common.ListStrings(old.Attr("deps")) {
			if strings.HasSuffix(item.Value, devVariantSuffix) {
				current.cargoDeps.replaced = append(slices.Clip(current.cargoDeps.replaced), item.Value)
			}
		}
		result.Imports[i] = current
	}
}
