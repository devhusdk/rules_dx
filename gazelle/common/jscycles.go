package common

import (
	"slices"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
)

func (n JSNaming) JoinCycles(args language.GenerateArgs, sources []JSSource, library func(JSSource) bool) {
	members := make(map[string]int)
	for i, source := range sources {
		if library(source) {
			members[ModuleIdentity(args.Rel, n.ModuleName(source.Src))] = i
		}
	}
	needs := make([][]int, len(sources))
	for _, i := range members {
		for _, ref := range sources[i].Refs {
			if j, ok := importedMember(args, ref, members); ok && j != i {
				needs[i] = append(needs[i], j)
			}
		}
	}
	for _, cycle := range cyclesOf(needs) {
		n.join(args, sources, cycle)
	}
}

func importedMember(args language.GenerateArgs, ref ImportRef, members map[string]int) (int, bool) {
	roots := []string{ref.Root}
	if !ref.Relative {
		roots = nil
		for _, candidate := range aliasCandidates(args.Config, ref.Root+ref.ModuleExt) {
			roots = append(roots, aliasRef(candidate, JSModuleExts).root)
		}
	}
	for _, root := range roots {
		for _, name := range ModuleNames(root) {
			if i, ok := members[name]; ok {
				return i, true
			}
		}
	}
	return 0, false
}

func cyclesOf(needs [][]int) [][]int {
	reached := make([][]bool, len(needs))
	for i := range needs {
		reached[i] = make([]bool, len(needs))
		open := slices.Clone(needs[i])
		for len(open) > 0 {
			next := open[len(open)-1]
			open = open[:len(open)-1]
			if !reached[i][next] {
				reached[i][next] = true
				open = append(open, needs[next]...)
			}
		}
	}
	var cycles [][]int
	placed := make([]bool, len(needs))
	for i := range needs {
		if placed[i] || !reached[i][i] {
			continue
		}
		var cycle []int
		for j := i; j < len(needs); j++ {
			if reached[i][j] && reached[j][i] {
				placed[j] = true
				cycle = append(cycle, j)
			}
		}
		cycles = append(cycles, cycle)
	}
	return cycles
}

func (n JSNaming) join(args language.GenerateArgs, sources []JSSource, cycle []int) {
	in := make(map[string]bool, len(cycle))
	for _, i := range cycle {
		in[sources[i].Src] = true
	}
	var shared []*rule.Rule
	if args.File != nil {
		for _, r := range args.File.Rules {
			srcs := LocalSources(args.File, r, "srcs")
			if r.Kind() == n.LibraryKind && len(srcs) > 1 && slices.ContainsFunc(srcs, func(src string) bool { return in[src] }) {
				shared = append(shared, r)
			}
		}
	}
	leader, held := cycle[0], ""
	if len(shared) > 0 {
		if len(shared) > 1 || slices.ContainsFunc(LocalSources(args.File, shared[0], "srcs"), func(src string) bool { return !in[src] && sourceOnDisk(args.Dir, src) }) {
			return
		}
		held = shared[0].Name()
		at := slices.IndexFunc(cycle, func(i int) bool { return sources[i].Name == held })
		if at < 0 {
			return
		}
		leader = cycle[at]
	}
	if slices.ContainsFunc(cycle, func(i int) bool {
		s := sources[i]
		return s.Tie != nil || s.Held && s.Library != held
	}) {
		return
	}
	name := sources[leader].Name
	for _, i := range cycle {
		s := &sources[i]
		s.Library, s.Held, s.Joined, s.Libraries = name, false, i != leader, nil
		sources[leader].Cycle = append(sources[leader].Cycle, s.Src)
		if i != leader {
			sources[leader].CycleRefs = append(sources[leader].CycleRefs, s.Refs...)
		}
	}
	sources[leader].Libraries = []string{name}
}

func (s JSSource) LibrarySources() []string {
	if len(s.Cycle) > 0 {
		return s.Cycle
	}
	return []string{s.Src}
}

func (s JSSource) LibraryRefs() []ImportRef {
	if len(s.CycleRefs) == 0 {
		return s.Refs
	}
	return JSImportRefs(slices.Concat(s.Refs, s.CycleRefs))
}
