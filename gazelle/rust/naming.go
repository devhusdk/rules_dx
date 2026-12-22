package rust

import (
	"fmt"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"

	"github.com/devhusdk/rules_dx/gazelle/common"
)

func IntegrationTestName(stem string) string {
	if strings.HasSuffix(stem, "_test") {
		return stem
	}
	return common.UnitTestName(stem)
}

func isSiblingLabel(c *config.Config, pkg, value, name string) bool {
	target, err := label.Parse(value)
	if err != nil {
		return false
	}
	if target.Repo == "@" || target.Repo == c.RepoName {
		target.Repo = ""
	}
	target = target.Abs("", pkg)
	return target.Repo == "" && target.Pkg == pkg && target.Name == name
}

func separateTestNames(c *config.Config, file *rule.File, gen []*rule.Rule) {
	byName := make(map[string][]*rule.Rule, len(gen))
	roots := make(map[string]string, len(gen))
	for _, r := range gen {
		byName[r.Name()] = append(byName[r.Name()], r)
		if unitTestOf(r) == "" {
			roots[r.Name()] = r.AttrString("crate_root")
		}
	}
	existing := make(map[string]*rule.Rule)
	if file != nil {
		for _, r := range file.Rules {
			existing[r.Name()] = r
		}
	}
	mappedTestKind := c.KindMap[testKind].KindName
	holds := func(r *rule.Rule, name string) bool {
		old := existing[name]
		if old == nil || r.Kind() != testKind || (old.Kind() != testKind && old.Kind() != mappedTestKind) {
			return false
		}
		root := r.AttrString("crate_root")
		if of := unitTestOf(r); of != "" {
			if isSiblingLabel(c, file.Pkg, old.AttrString("crate"), of) {
				return true
			}
			root = roots[of]
		}
		return root != "" && effectiveCrateRoot(old) == root
	}
	keeper := func(name string) *rule.Rule {
		claimants := byName[name]
		for _, r := range claimants {
			if holds(r, name) {
				return r
			}
		}
		if existing[name] != nil {
			return nil
		}
		for _, r := range claimants {
			if unitTestOf(r) == "" {
				return r
			}
		}
		return claimants[0]
	}
	clashing := make(map[string]bool)
	for name, claimants := range byName {
		clashing[name] = len(claimants) > 1
	}
	for _, r := range gen {
		old := r.Name()
		if r.Kind() != testKind || !clashing[old] || keeper(old) == r {
			continue
		}
		qualifier := "_integration"
		if unitTestOf(r) != "" {
			qualifier = "_unit"
		}
		stem, name := strings.TrimSuffix(old, "_test"), old
		for len(byName[name]) > 0 || (existing[name] != nil && !holds(r, name)) {
			stem += qualifier
			name = common.UnitTestName(stem)
		}
		byName[old] = slices.DeleteFunc(byName[old], func(other *rule.Rule) bool { return other == r })
		byName[name] = append(byName[name], r)
		r.SetName(name)
	}
}

func BuildScriptName(packageName string) (string, error) {
	stem, err := common.Normalize(packageName)
	if err != nil {
		return "", err
	}
	return stem + "_build_script", nil
}

func CrateName(name string) (string, error) {
	if name == "" {
		return "", fmt.Errorf("naming: %q is not a Cargo crate name; use ASCII letters, digits, '-' or '_'", name)
	}
	for i := 0; i < len(name); i++ {
		b := name[i]
		if !(b >= 'a' && b <= 'z' || b >= 'A' && b <= 'Z' || b >= '0' && b <= '9' || b == '-' || b == '_') {
			return "", fmt.Errorf("naming: %q is not a Cargo crate name; use ASCII letters, digits, '-' or '_'", name)
		}
	}
	return strings.ReplaceAll(name, "-", "_"), nil
}
