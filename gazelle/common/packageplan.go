package common

import (
	"path"
	"slices"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
)

type PlannedRule struct {
	Rule    *rule.Rule
	Source  string
	Holder  *rule.Rule
	Blocked string
	Reads   []string
	Parse   func(content []byte) []string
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
	return PlanSources(kind, name, src, []string{src}, parse), nil
}

type PackagePlan struct {
	Language      string
	ProgramKind   string
	SupportSuffix string
	Sources       func() (srcs, tests []string, err error)
	Libraries     func(libName string, srcs []string) []PlannedRule
	Test          func(src string) (PlannedRule, error)
	Programs      func() ([]PlannedRule, error)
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
	srcs, tests = Placeable(args, kinds, srcs), Placeable(args, kinds, tests)
	var programs []PlannedRule
	if plan.Programs != nil {
		if programs, err = plan.Programs(); err != nil {
			return fail(err)
		}
	}
	lostProgram := LostProgram(args, kinds)
	owns := func(libName string) func(*rule.Rule) bool {
		byName := OwnsByName(args, libName)
		return func(r *rule.Rule) bool {
			if r.Kind() == plan.ProgramKind {
				return lostProgram(r)
			}
			return byName(r) || losesSupportFiles(args, plan, kinds, r)
		}
	}
	if len(srcs) == 0 && len(tests) == 0 && len(programs) == 0 {
		return MergeStaleOwned(args, language.GenerateResult{}, kinds, owns(""))
	}
	libName, err := PackageLibraryName(args, plan.Language, kinds)
	if err != nil {
		return fail(err)
	}
	owners := FileOwners(args, kinds)
	planned := plan.Libraries(libName, srcs)
	var claimants []Claimant
	for _, p := range planned {
		claimants = append(claimants, Claimant{Name: p.Rule.Name(), Source: p.Source, Kind: p.Rule.Kind()})
	}
	yielded := make(map[*rule.Rule]bool)
	for _, src := range tests {
		test, testErr := plan.Test(src)
		if testErr != nil {
			return fail(testErr)
		}
		if owners.adopts(src, test.Rule) {
			continue
		}
		planned = append(planned, test)
		claim := Claimant{Name: test.Rule.Name(), Source: test.Source, Kind: test.Rule.Kind()}
		if holder := owners.testsOther(args, src, test.Rule); holder != nil {
			claim.Source, claim.Holder, claim.Sole, claim.Yield = path.Join(args.Rel, src), holder, true, func() { yielded[test.Rule] = true }
		}
		claimants = append(claimants, claim)
	}
	claims, unclaimed := ProgramClaims(programs)
	claimants = append(claimants, claims...)
	left := WithoutStale(args, kinds, owns(libName))
	if claimErr := CheckClaims(left.File, args.OtherGen, YieldClaims(left, plan.Language, claimants)); claimErr != nil {
		return fail(claimErr)
	}
	planned = slices.DeleteFunc(planned, func(p PlannedRule) bool { return yielded[p.Rule] })
	var result language.GenerateResult
	for _, p := range slices.Concat(planned, unclaimed()) {
		result.Gen = append(result.Gen, p.Rule)
		result.Imports = append(result.Imports, WrapImportSet(ReadImports(args, plan.Language, p.Reads, p.Parse, rep)))
	}
	if rep.Failed() {
		return language.GenerateResult{}
	}
	MarkFixtureTestonly(args, result.Gen...)
	return MergeStaleOwned(args, result, kinds, owns(libName))
}

func losesSupportFiles(args language.GenerateArgs, plan PackagePlan, kinds map[string]rule.KindInfo, r *rule.Rule) bool {
	libName, err := PackageLibraryName(args, plan.Language, kinds)
	suffix := plan.SupportSuffix
	return suffix != "" && err == nil && r.Name() == libName+suffix && r.Attr("data") != nil && len(ruleSources(args.File, r)) == 0
}
