package common

import (
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/resolve"
	"github.com/bazelbuild/bazel-gazelle/rule"
)

const npmMemberIndex = "npm_package_member"

var (
	npmMemberKinds     = []string{"javascript_library", "typescript_library"}
	npmMemberLanguages = []string{"javascript", "typescript"}
)

const (
	NpmPackageKind  = "npm_package"
	NpmManifestKind = "javascript_manifest"
)

func gonePackageMember(args language.GenerateArgs, r *rule.Rule, src string) bool {
	return r.Kind() == NpmPackageKind && MissingPackage(args.Config, label.New(args.Config.RepoName, args.Rel, ""), src)
}

func NpmManifestKindInfo() rule.KindInfo {
	return rule.KindInfo{
		MatchAttrs:     []string{"src"},
		NonEmptyAttrs:  map[string]bool{"src": true},
		MergeableAttrs: map[string]bool{"src": true},
	}
}

func NpmPackageKindInfo() rule.KindInfo {
	return rule.KindInfo{
		NonEmptyAttrs:  map[string]bool{"srcs": true},
		MergeableAttrs: map[string]bool{"srcs": true},
		ResolveAttrs:   map[string]bool{"srcs": true},
	}
}

func npmMemberSpecs(c *config.Config, r *rule.Rule, pkg string) []resolve.ImportSpec {
	if !slices.Contains(npmMemberKinds, r.Kind()) || r.AttrBool("testonly") {
		return nil
	}
	for dir := range Ancestors(pkg) {
		if dir == "" {
			break
		}
		if packaged, err := IsPnpmPackage(c, dir); err == nil && packaged {
			if dir == pkg || slices.ContainsFunc(strings.Split(strings.TrimPrefix(pkg, dir), "/"), isNpmTestDir) {
				break
			}
			return []resolve.ImportSpec{{Lang: npmMemberIndex, Imp: dir}}
		}
	}
	return nil
}

func isNpmTestDir(name string) bool {
	return name == "__tests__" || name == "__mocks__"
}

func resolveNpmPackage(ix *resolve.RuleIndex, r *rule.Rule, from label.Label) {
	var nested []string
	for _, language := range npmMemberLanguages {
		for _, found := range ix.FindRulesByImport(resolve.ImportSpec{Lang: npmMemberIndex, Imp: from.Pkg}, language) {
			nested = append(nested, found.Label.Rel(from.Repo, from.Pkg).String())
		}
	}
	slices.Sort(nested)
	r.SetAttr("srcs", append(r.AttrStrings("srcs"), slices.Compact(nested)...))
}
