package common

import (
	"path"
	"slices"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
)

type LibrarySplit struct {
	Name string
	Srcs []string
}

func LibrarySplits(args language.GenerateArgs, kinds map[string]rule.KindInfo, kind, conventional string, candidates []string) []LibrarySplit {
	var splits []LibrarySplit
	if args.File != nil {
		entries := NewEntries(args, kinds)
		for _, r := range args.File.Rules {
			if r.Kind() != kind || r.Name() == conventional {
				continue
			}
			var srcs []string
			foreign := false
			for _, src := range LocalSources(args.File, r, "srcs") {
				if src = path.Clean(src); slices.Contains(candidates, src) {
					srcs = append(srcs, src)
				} else if !entries.Gone(src) {
					foreign = true
				}
			}
			if foreign || len(srcs) == 0 {
				continue
			}
			slices.Sort(srcs)
			splits = append(splits, LibrarySplit{Name: r.Name(), Srcs: slices.Compact(srcs)})
		}
	}
	if left := FileOwners(args, kinds).Left(candidates, kind, conventional); len(left) > 0 {
		splits = append(splits, LibrarySplit{Name: conventional, Srcs: left})
	}
	return splits
}
