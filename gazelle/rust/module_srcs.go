package rust

import (
	_ "embed"
	"encoding/json"
	"fmt"
	"slices"
	"sync"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/devhusdk/rules_dx/gazelle/common"
)

const (
	moduleSrcsKind      = "module_srcs"
	moduleSrcsName      = "module_srcs"
	moduleSrcsDirective = "dx_module_srcs"
)

//go:embed unshipped_packages.json
var unshippedPackagesJSON []byte

var unshippedPackages = sync.OnceValue(func() []string {
	var patterns []string
	if err := json.Unmarshal(unshippedPackagesJSON, &patterns); err != nil {
		panic("unshipped_packages.json: " + err.Error())
	}
	return patterns
})

func moduleSrcsLoads() rule.LoadInfo {
	return rule.LoadInfo{Name: "//tools/testing:module_srcs.bzl", Symbols: []string{moduleSrcsKind}}
}

func (l *rustLang) planModuleSrcs(args language.GenerateArgs) ([]*rule.Rule, error) {
	if args.File == nil && len(args.OtherGen) == 0 {
		return nil, nil
	}
	if args.File != nil && slices.ContainsFunc(args.File.Rules, func(r *rule.Rule) bool { return r.Name() == moduleSrcsName }) {
		return nil, nil
	}
	if common.MatchesAnyGlob(unshippedPackages(), args.Rel) {
		root, err := l.cargoManifestAt(args.Config.RepoRoot, "")
		if err != nil {
			return nil, err
		}
		if root == nil || !common.MatchesAnyGlob(root.workspaceMembers, args.Rel) {
			return nil, nil
		}
	}
	return []*rule.Rule{rule.NewRule(moduleSrcsKind, moduleSrcsName)}, nil
}

func (l *rustLang) FinishPackage(args language.GenerateArgs) (language.GenerateResult, []common.GenerationError) {
	if !moduleSrcsEnabled(args.Config) {
		return language.GenerateResult{}, nil
	}
	defer common.OriginalKinds(args, l.Kinds())()
	pkg := common.InPackage(args.Rel)
	gen, err := l.planModuleSrcs(args)
	if err != nil {
		return language.GenerateResult{}, []common.GenerationError{{Language: languageName, Package: pkg, Message: err.Error()}}
	}
	if claimErr := common.CheckClaims(args.File, args.OtherGen, generatedClaims(args.Rel, gen)); claimErr != nil {
		return language.GenerateResult{}, []common.GenerationError{{Language: languageName, Package: pkg, Message: fmt.Sprintf("rust: %s: %v", args.Rel, claimErr)}}
	}
	return language.GenerateResult{Gen: gen, Imports: make([]any, len(gen))}, nil
}
