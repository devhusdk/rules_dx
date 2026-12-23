package common

import (
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
)

type PlannedRule struct {
	Rule        *rule.Rule
	Source      string
	Handwritten bool
	Reads       []string
	Parse       func(content []byte) []string
}

func PlanSources(kind, name, source string, srcs []string, parse func(content []byte) []string) PlannedRule {
	r := rule.NewRule(kind, name)
	r.SetAttr("srcs", srcs)
	return PlannedRule{Rule: r, Source: source, Reads: srcs, Parse: parse}
}

func PlanTest(kind, src string, targetName func(src string) (string, error), parse func(content []byte) []string) (PlannedRule, error) {
	name, err := targetName(src)
	if err != nil {
		return PlannedRule{}, err
	}
	planned := PlanSources(kind, name, src, []string{src}, parse)
	SizeSmall(planned.Rule)
	return planned, nil
}

type PackagePlan struct {
	Language  string
	Sources   func() (srcs, tests []string, err error)
	Libraries func(libName string, srcs []string) []PlannedRule
	Test      func(src string) (PlannedRule, error)
}

func GeneratePackage(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep Reporter, plan PackagePlan) language.GenerateResult {
	fail := func(err error) language.GenerateResult {
		rep.Fail(InPackage(args.Rel), "%s: %s: %v", plan.Language, args.Rel, err)
		return language.GenerateResult{}
	}
	srcs, tests, err := plan.Sources()
	if err != nil {
		return fail(err)
	}
	if len(srcs) == 0 && len(tests) == 0 {
		return MergeStaleOwned(args, language.GenerateResult{}, kinds, OwnsByName(args, ""))
	}
	libName, err := PackageTargetName(args)
	if err != nil {
		return fail(err)
	}
	planned := plan.Libraries(libName, srcs)
	for _, src := range tests {
		test, testErr := plan.Test(src)
		if testErr != nil {
			return fail(testErr)
		}
		planned = append(planned, test)
	}
	var claimants []Claimant
	for _, p := range planned {
		if !p.Handwritten {
			claimants = append(claimants, Claimant{Name: p.Rule.Name(), Source: p.Source, Kind: p.Rule.Kind()})
		}
	}
	if claimErr := CheckClaims(args.File, args.OtherGen, claimants); claimErr != nil {
		return fail(claimErr)
	}
	var result language.GenerateResult
	for _, p := range planned {
		result.Gen = append(result.Gen, p.Rule)
		result.Imports = append(result.Imports, WrapImportSet(ReadImports(args, plan.Language, p.Reads, p.Parse, rep)))
	}
	if rep.Failed() {
		return language.GenerateResult{}
	}
	MarkFixtureTestonly(args, result.Gen...)
	return MergeStaleOwned(args, result, kinds, OwnsByName(args, libName))
}
