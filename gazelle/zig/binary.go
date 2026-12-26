package zig

import (
	"maps"
	"path/filepath"
	"slices"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
)

type moduleFiles map[string]fileFacts

func isModuleSource(file string) bool {
	return isSupported(file) && !IsTestSource(file) && !IsBuildScript(file)
}

func readModuleFiles(args language.GenerateArgs, facts func(content []byte) fileFacts) moduleFiles {
	files := make(moduleFiles)
	for _, file := range args.RegularFiles {
		if !isModuleSource(file) {
			continue
		}
		if content, err := common.ReadSource(filepath.Join(args.Dir, filepath.FromSlash(file))); err == nil {
			files[file] = facts(content)
		}
	}
	return files
}

func (m moduleFiles) has(file string) bool {
	_, present := m[file]
	return present
}

func (m moduleFiles) imports(main string) []string {
	var names []string
	for file := range m.reach(main) {
		names = append(names, m[file].imports...)
	}
	return names
}

func (m moduleFiles) reach(from ...string) map[string]bool {
	reached := make(map[string]bool)
	for len(from) > 0 {
		file := from[len(from)-1]
		from = from[:len(from)-1]
		if reached[file] {
			continue
		}
		reached[file] = true
		for _, ref := range m[file].fileRefs {
			if imported, _ := resolveRef(file, ref); m.has(imported) {
				from = append(from, imported)
			}
		}
	}
	return reached
}

func (m moduleFiles) hasRoot(args language.GenerateArgs, name string) bool {
	return common.ExistingRule(args.File, LibraryKind, name) != nil ||
		slices.ContainsFunc(RootCandidates(name), func(root string) bool {
			facts, present := m[root]
			return present && !facts.main
		})
}

func (m moduleFiles) onlyInBinaries(args language.GenerateArgs, rep common.Reporter) map[string]bool {
	var mains []string
	for file, facts := range m {
		if facts.main {
			mains = append(mains, file)
		}
	}
	if len(mains) == 0 {
		return nil
	}
	var hints []string
	if args.Rel == "" {
		hints = append(hints, rootHint(args, rep))
	}
	name, err := common.PackageTargetName(args, hints...)
	if err != nil || m.hasRoot(args, name) {
		return nil
	}
	mains = slices.AppendSeq(mains, maps.Keys(common.FileOwners(args, zigKinds).Where(func(o common.Owner) bool {
		return o.Ours() && o.Kind == BinaryKind && o.Attr == "srcs"
	})))
	only := m.reach(mains...)
	var others []string
	for file := range m {
		if !only[file] {
			others = append(others, file)
		}
	}
	shared := m.reach(others...)
	maps.DeleteFunc(only, func(file string, _ bool) bool { return m[file].main || shared[file] })
	return only
}

func (m moduleFiles) reachFromLibrary(inBinaries map[string]bool) map[string]bool {
	var sources []string
	for file, facts := range m {
		if !facts.main && !inBinaries[file] {
			sources = append(sources, file)
		}
	}
	return m.reach(sources...)
}

func (m moduleFiles) setSources(args language.GenerateArgs, joined span, r *rule.Rule, existing common.ExistingBinary, main string) error {
	refs := make(map[string][]string)
	var srcs []string
	for file := range m.reach(main) {
		refs[file] = m[file].fileRefs
		if file != main {
			srcs = append(srcs, file)
		}
	}
	if existing.Edited {
		for _, file := range common.ListedFiles(args, existing.Rule, "srcs") {
			if slices.Contains(args.RegularFiles, file) {
				srcs = append(srcs, file)
			}
		}
	}
	slices.Sort(srcs)
	if len(srcs) > 0 {
		r.SetAttr("srcs", slices.Compact(srcs))
	}
	return joined.setFileRefs(args, r, refs)
}
