package zig

import (
	"fmt"
	"maps"
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
)

type moduleFiles map[string]fileFacts

type binaryFiles struct {
	only  map[string]bool
	loose map[string]bool
}

func isModuleSource(file string) bool {
	return isSupported(file) && !IsTestSource(file) && !IsBuildScript(file)
}

func isTestFile(file string) bool {
	return isSupported(file) && IsTestSource(file) && !IsBuildScript(file)
}

func testName(src string) (string, error) { return common.SnakeName(src, SupportedExts) }

func readFiles(args language.GenerateArgs, facts func(content []byte) fileFacts, reads func(file string) bool) moduleFiles {
	files := make(moduleFiles)
	for _, file := range args.RegularFiles {
		if !reads(file) {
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

func (m moduleFiles) imports(main string, loose map[string]bool) []string {
	var names []string
	for file := range m.program(main, loose) {
		names = append(names, m[file].imports...)
	}
	return names
}

func (m moduleFiles) program(main string, loose map[string]bool) map[string]bool {
	files := m.reach(main)
	for {
		var mates []string
		for file := range files {
			for _, dir := range foldersBelow(path.Dir(file)) {
				for mate := range loose {
					if path.Dir(mate) == dir && !files[mate] {
						mates = append(mates, mate)
					}
				}
			}
		}
		if len(mates) == 0 {
			return files
		}
		maps.Copy(files, m.reach(mates...))
	}
}

func (m moduleFiles) reach(from ...string) map[string]bool {
	reached := make(map[string]bool)
	from = slices.Clone(from)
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

func (m moduleFiles) inExisting(args language.GenerateArgs, rules writtenRules, name string) (listed []string, all bool) {
	if slices.ContainsFunc(RootCandidates(name), func(root string) bool { return m.has(root) && !m[root].main }) {
		return nil, true
	}
	existing := common.ExistingRule(args.File, LibraryKind, name)
	if existing == nil || rules.runs(existing) || rules.lost(existing) && !spanOf(args.Config, args.Rel).rooted {
		return nil, false
	}
	if !m.has(existing.AttrString("main")) {
		return nil, true
	}
	for file := range m {
		if !m[file].main && slices.ContainsFunc(rules.owners.Of(file), func(o common.Owner) bool { return o.Ours() && o.Kind == LibraryKind && o.Name == name }) {
			listed = append(listed, file)
		}
	}
	return listed, false
}

func (m moduleFiles) onlyInBinaries(args language.GenerateArgs, rules writtenRules, rep common.Reporter) binaryFiles {
	var mains []string
	for file, facts := range m {
		if facts.main {
			mains = append(mains, file)
		}
	}
	if len(mains) == 0 {
		return binaryFiles{}
	}
	name, err := libraryName(args, rep.Fail)
	if err != nil {
		return binaryFiles{}
	}
	others, all := m.inExisting(args, rules, name)
	if all {
		return binaryFiles{}
	}
	imported := m.reach(mains...)
	mains = slices.AppendSeq(mains, maps.Keys(common.FileOwners(args, zigKinds).Where(func(o common.Owner) bool {
		return o.Ours() && o.Kind == BinaryKind && o.Attr == "srcs" && !rules.renews(o.Name)
	})))
	only := m.reach(mains...)
	for file := range m {
		if !only[file] {
			others = append(others, file)
		}
	}
	shared := m.reach(others...)
	loose := make(map[string]bool)
	if !slices.ContainsFunc(others, func(file string) bool { return !strings.Contains(file, "/") && rules.places(file) }) {
		for file, facts := range m {
			if strings.Contains(file, "/") && !facts.main && !imported[file] && rules.places(file) {
				loose[file] = true
			}
		}
		maps.Copy(only, loose)
		shared = nil
	}
	maps.DeleteFunc(only, func(file string, _ bool) bool { return m[file].main || shared[file] })
	return binaryFiles{only, loose}
}

func libraryName(args language.GenerateArgs, fail common.FailFunc) (string, error) {
	var hints []string
	if args.Rel == "" {
		hints = append(hints, rootHint(args, fail))
	}
	return common.PackageTargetName(args, hints...)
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

func (m moduleFiles) setSources(args language.GenerateArgs, joined span, r *rule.Rule, existing common.ExistingBinary, main string, loose map[string]bool) error {
	refs := make(map[string][]string)
	var srcs []string
	for file := range m.program(main, loose) {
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

func (m moduleFiles) setTestSources(args language.GenerateArgs, joined span, r *rule.Rule, main string) error {
	files := m.reach(main)
	srcs := slices.DeleteFunc(slices.Sorted(maps.Keys(files)), func(file string) bool { return file == main })
	if len(srcs) > 0 {
		r.SetAttr("srcs", srcs)
	}
	existing := common.NewEntries(args, zigKinds).Existing(r)
	listsMore := existing != nil && existing.Attr("extra_srcs") != nil
	refs := make(map[string][]string)
	for file := range files {
		refs[file] = nil
	}
	for file := range files {
		for _, raw := range m[file].fileRefs {
			ref, _ := resolveRef(file, raw)
			if listsMore && path.Dir(ref) != "." && !slices.Contains(args.RegularFiles, ref) {
				continue
			}
			with := maps.Clone(refs)
			with[file] = append(slices.Clone(refs[file]), raw)
			if err := joined.setFileRefs(args, makeRule(TestKind, r.Name(), main, srcs), with); err != nil {
				common.NoticeSkippedFile(path.Join(args.Rel, main), fmt.Sprintf("does not build in zig_test %q: %v", r.Name(), err))
				continue
			}
			refs = with
		}
	}
	return joined.setFileRefs(args, r, refs)
}
