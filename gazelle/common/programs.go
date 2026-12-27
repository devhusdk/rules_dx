package common

import (
	"path"
	"slices"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
)

type Program struct {
	Source  string
	Binary  string
	Srcs    []string
	Blocked string
}

type ProgramSpec struct {
	Kind          string
	CoveringKinds []string
	FindsSrcs     bool
	MayBeProgram  func(src string) bool
	Parse         func(content []byte) []string
}

func (s ProgramSpec) runs(args language.GenerateArgs, r *rule.Rule, p Program) bool {
	if r == nil || r.Kind() != s.Kind || r.Name() != p.Binary || HasComputedSources(r) || !slices.Equal(BinaryMain(args.File, r), []string{p.Source}) {
		return false
	}
	srcs := LocalSources(args.File, r, "srcs")
	if s.FindsSrcs {
		return len(srcs) == len(ExprSources(args.File, r.Attr("srcs")))
	}
	return slices.Equal(srcs, p.Srcs)
}

func (s ProgramSpec) covered(args language.GenerateArgs, programs []Program, p Program) bool {
	return args.File != nil && slices.ContainsFunc(args.File.Rules, func(r *rule.Rule) bool {
		if !slices.Contains(s.CoveringKinds, r.Kind()) || !slices.Contains(slices.Concat(LocalSources(args.File, r, "srcs"), LocalSources(args.File, r, "main")), p.Source) {
			return false
		}
		return p.Blocked != "" || !slices.ContainsFunc(programs, func(other Program) bool { return s.runs(args, r, other) })
	})
}

func (s ProgramSpec) Plan(args language.GenerateArgs, kinds map[string]rule.KindInfo, programs []Program) []PlannedRule {
	lost := LostProgram(args, kinds)
	left := WithoutStale(args, kinds, func(r *rule.Rule) bool { return r.Kind() == s.Kind && lost(r) })
	var served, others []Program
	for _, p := range programs {
		if s.runs(left, ExistingRule(left.File, s.Kind, p.Binary), p) {
			served = append(served, p)
		} else {
			others = append(others, p)
		}
	}
	var planned []PlannedRule
	for _, p := range slices.Concat(served, others) {
		existing := ExistingRule(left.File, s.Kind, p.Binary)
		runner := slices.IndexFunc(programs, func(other Program) bool { return s.runs(left, existing, other) })
		holder, own := OwnMain(left, kinds, existing, p.Source, func(src string) bool {
			if !slices.Contains(args.RegularFiles, src) {
				return s.MayBeProgram(src)
			}
			return runner >= 0 && programs[runner].Source == src
		})
		if own || s.covered(left, programs, p) {
			continue
		}
		if holder == nil && existing != nil && runner < 0 {
			holder = existing
		}
		binary := PlanSources(s.Kind, p.Binary, path.Join(args.Rel, p.Source), p.Srcs, s.Parse)
		if written := ExistingRule(args.File, s.Kind, p.Binary); len(p.Srcs) > 1 || written != nil && written.Attr("main") != nil {
			binary.Rule.SetAttr("main", p.Source)
		}
		binary.Holder, binary.Blocked = holder, p.Blocked
		planned = append(planned, binary)
	}
	return planned
}

func ProgramClaims(programs []PlannedRule) (claimants []Claimant, left func() []PlannedRule) {
	yielded := make(map[string]bool)
	for _, p := range programs {
		claimants = append(claimants, Claimant{Name: p.Rule.Name(), Source: p.Source, Kind: p.Rule.Kind(), Holder: p.Holder, Blocked: p.Blocked, Sole: true, Yield: func() { yielded[p.Source] = true }})
	}
	return claimants, func() []PlannedRule {
		return slices.DeleteFunc(slices.Clone(programs), func(p PlannedRule) bool { return yielded[p.Source] })
	}
}
