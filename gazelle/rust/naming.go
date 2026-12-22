package rust

import (
	"fmt"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"

	"github.com/devhusdk/rules_dx/gazelle/common"
)

func IntegrationTestName(stem string) string {
	if strings.HasSuffix(stem, "_test") {
		return stem
	}
	return common.UnitTestName(stem)
}

func siblingName(c *config.Config, pkg, value string) (string, bool) {
	target, err := label.Parse(value)
	if err != nil {
		return "", false
	}
	if target.Repo == "@" || target.Repo == c.RepoName {
		target.Repo = ""
	}
	target = target.Abs("", pkg)
	return target.Name, target.Repo == "" && target.Pkg == pkg
}

func isSiblingLabel(c *config.Config, pkg, value, name string) bool {
	sibling, ok := siblingName(c, pkg, value)
	return ok && sibling == name
}

func separateTestNames(args language.GenerateArgs, files []string, edition string, names adoption, gen []*rule.Rule) {
	used := make(map[string]bool, len(gen))
	var settled, integration, unit []*rule.Rule
	for _, r := range gen {
		switch {
		case r.Kind() != testKind || names.adopted[r]:
			used[r.Name()] = true
			settled = append(settled, r)
		case unitTestOf(r) == "":
			integration = append(integration, r)
		default:
			unit = append(unit, r)
		}
	}
	stays := remainingRules(args, files, edition, names.rivals, gen, settled)
	mayBeOutput := common.MayBeOutput(args, rustKinds)
	dangling := func(old *rule.Rule) bool {
		crate, sibling := siblingName(args.Config, args.Rel, old.AttrString("crate"))
		return sibling && !used[crate] && existingRule(args.File, crate) == nil && !mayBeOutput(crate)
	}
	free := func(name string, reportKind bool) bool {
		if used[name] {
			return false
		}
		old := existingRule(args.File, name)
		if old != nil && old.Kind() != testKind {
			return reportKind
		}
		return old == nil || !old.ShouldKeep() && (dangling(old) || !stays(old))
	}
	var clashing []*rule.Rule
	for _, r := range slices.Concat(integration, unit) {
		if !free(r.Name(), true) {
			clashing = append(clashing, r)
			continue
		}
		used[r.Name()] = true
	}
	for _, r := range clashing {
		qualifier := "_integration"
		if unitTestOf(r) != "" {
			qualifier = "_unit"
		}
		stem := strings.TrimSuffix(r.Name(), "_test")
		for !free(r.Name(), false) {
			stem += qualifier
			r.SetName(common.UnitTestName(stem))
		}
		used[r.Name()] = true
	}
}

func existingRule(file *rule.File, name string) *rule.Rule {
	if file == nil {
		return nil
	}
	if i := slices.IndexFunc(file.Rules, func(r *rule.Rule) bool { return r.Name() == name }); i >= 0 {
		return file.Rules[i]
	}
	return nil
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
