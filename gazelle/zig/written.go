package zig

import (
	"errors"
	"io/fs"
	"maps"
	"os"
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/buildtools/build"
)

type writtenRules struct {
	args    language.GenerateArgs
	library string
	lost    func(*rule.Rule) bool
	owners  *common.Owners
}

func rulesOf(args language.GenerateArgs) writtenRules {
	library, err := libraryName(args, func(common.PackageRef, string, ...any) {})
	if err != nil {
		library = ""
	}
	return writtenRules{
		args:    args,
		library: library,
		lost:    common.LostProgram(args, zigKinds),
		owners:  common.FileOwners(args, zigKinds),
	}
}

func (w writtenRules) generated(r *rule.Rule) bool {
	return w.named(r) && (r.Kind() != BinaryKind || !w.lost(r) || !w.nested(r) || w.asWritten(r))
}

func (w writtenRules) nested(r *rule.Rule) bool {
	return slices.ContainsFunc(common.ListedFiles(w.args, r, "srcs"), func(file string) bool {
		_, err := os.Stat(filepath.Join(w.args.Dir, filepath.FromSlash(file)))
		return err == nil && strings.Contains(file, "/")
	})
}

func (w writtenRules) renews(binary string) bool {
	r := common.ExistingRule(w.args.File, BinaryKind, binary)
	return r != nil && w.generated(r) && !common.NewEntries(w.args, zigKinds).EditedProgram(r)
}

func (w writtenRules) named(r *rule.Rule) bool {
	switch r.Kind() {
	case LibraryKind:
		return r.Name() == w.library
	case BinaryKind:
		main := r.AttrString("main")
		stem := strings.TrimSuffix(main, path.Ext(main))
		named := isSupported(main) && !strings.ContainsAny(main, "/:") && (r.Name() == stem || r.Name() == common.BinaryName(stem))
		return named && (w.lost(r) || definesMain(filepath.Join(w.args.Dir, main)))
	}
	return false
}

func (w writtenRules) elsewhere(o common.Owner, generated func(*rule.Rule) bool) bool {
	switch {
	case !o.Ours():
		return false
	case o.Kind == TestKind:
		return o.Attr != "main" && (o.Attr != "srcs" || !w.generatedTest(common.ExistingRule(w.args.File, o.Kind, o.Name)))
	}
	r := common.ExistingRule(w.args.File, o.Kind, o.Name)
	return r == nil || !generated(r)
}

func (w writtenRules) generatedTest(r *rule.Rule) bool {
	if r == nil {
		return false
	}
	main, srcs := r.AttrString("main"), r.AttrStrings("srcs")
	if main == "" && len(srcs) == 1 {
		main = srcs[0]
	}
	if !isTestFile(main) || strings.ContainsAny(main, ":\\@") || r.Attr("srcs") != nil && len(srcs) == 0 {
		return false
	}
	name, err := testName(main)
	return err == nil && name == r.Name() && !slices.ContainsFunc(srcs, func(src string) bool {
		return !isModuleSource(src) && !isTestFile(src) || strings.ContainsAny(src, ":\\@") || strings.Contains(src, "/") && src != main && !w.inModule(src)
	})
}

func (w writtenRules) inModule(file string) bool {
	return slices.ContainsFunc(w.owners.Of(file), func(o common.Owner) bool { return o.Ours() && (o.Kind == LibraryKind || o.Kind == BinaryKind) })
}

func (w writtenRules) places(file string) bool { return w.placesBeside(file, w.generated) }

func (w writtenRules) placesBeside(file string, generated func(*rule.Rule) bool) bool {
	owners := w.owners.Of(file)
	if strings.Contains(file, "/") && IsTestSource(file) {
		return len(owners) == 0
	}
	return !slices.ContainsFunc(owners, func(o common.Owner) bool {
		return w.elsewhere(o, generated) && (o.Kind != LibraryKind || !slices.ContainsFunc(owners, func(o common.Owner) bool {
			return o.Ours() && o.Kind == LibraryKind && o.Name == w.library
		}))
	})
}

func (w writtenRules) runs(library *rule.Rule) bool {
	main := library.AttrString("main")
	return isSupported(main) && !strings.ContainsAny(main, "/:") && !common.Excluded(w.args.Config, path.Join(w.args.Rel, main)) &&
		definesMain(filepath.Join(w.args.Dir, main))
}

func (w writtenRules) stale(r *rule.Rule) bool {
	if r.Kind() == TestKind {
		return w.generatedTest(r) && w.lost(r)
	}
	return w.named(r) && (w.lost(r) || r.Kind() == LibraryKind && w.runs(r)) && w.asWritten(r)
}

func (w writtenRules) asWritten(r *rule.Rule) bool {
	files, ok := w.filesBefore(r)
	if !ok {
		return false
	}
	main := r.AttrString("main")
	srcs := slices.Sorted(maps.Keys(files))
	if r.Kind() == BinaryKind {
		srcs = slices.DeleteFunc(srcs, func(file string) bool { return file == main })
	} else {
		ordered, err := OrderRootFirst(r.Name(), main, srcs, func(src string) bool { return files[src].main })
		if err != nil || ordered[0] != main {
			return false
		}
		srcs = ordered[1:]
	}
	refs := make(map[string][]string)
	for file, facts := range files {
		refs[file] = facts.fileRefs
	}
	withoutMain := maps.Clone(refs)
	withoutMain[main] = nil
	return slices.ContainsFunc([]map[string][]string{refs, withoutMain}, func(refs map[string][]string) bool {
		want, err := w.write(r.Kind(), r.Name(), main, srcs, refs)
		return err == nil && common.SameAttrs(w.args.File, r, want)
	})
}

func (w writtenRules) filesBefore(r *rule.Rule) (moduleFiles, bool) {
	main, srcs := r.AttrString("main"), r.AttrStrings("srcs")
	entries := common.NewEntries(w.args, zigKinds)
	folders := map[string]bool{".": r.Kind() == LibraryKind}
	listed := []string{main}
	for _, src := range srcs {
		if !isModuleSource(src) {
			return nil, false
		}
		listed = append(listed, src)
		for _, in := range foldersBelow(path.Dir(src)) {
			folders[in] = true
		}
	}
	args := w.args
	args.RegularFiles = nil
	for folder, whole := range folders {
		files, err := listFiles(args.Config, args.Rel, folder)
		if err != nil && !errors.Is(err, fs.ErrNotExist) {
			return nil, false
		}
		for _, file := range files {
			if slices.Contains(listed, file) || whole && w.placesBeside(file, w.named) {
				args.RegularFiles = append(args.RegularFiles, file)
			}
		}
	}
	files := readFiles(args, analyze, isModuleSource)
	for _, file := range listed {
		facts, present := files[file]
		if !present && !entries.Gone(file) {
			return nil, false
		}
		if file == main {
			facts.main = false
		}
		files[file] = facts
	}
	var from []string
	for file, facts := range files {
		if !facts.main {
			from = append(from, file)
		}
	}
	reached := files.reach(from...)
	maps.DeleteFunc(files, func(file string, _ fileFacts) bool { return !reached[file] })
	return files, true
}

func (w writtenRules) write(kind, name, main string, srcs []string, refs map[string][]string) (*rule.Rule, error) {
	args := w.args
	args.File = &rule.File{File: w.args.File.File, Pkg: w.args.File.Pkg, Path: w.args.File.Path}
	for _, r := range w.args.File.Rules {
		if _, ours := zigKinds[r.Kind()]; !ours {
			args.File.Rules = append(args.File.Rules, r)
		}
	}
	args.RegularFiles = nil
	folders := map[string]bool{".": true}
	for _, src := range srcs {
		folders[path.Dir(src)] = true
	}
	for folder := range folders {
		files, err := listFiles(args.Config, args.Rel, folder)
		if err != nil && !errors.Is(err, fs.ErrNotExist) {
			return nil, err
		}
		args.RegularFiles = append(args.RegularFiles, files...)
	}
	want := makeRule(kind, name, main, srcs)
	if err := (span{}).setFileRefs(args, want, refs); err != nil {
		return nil, err
	}
	common.MarkFixtureTestonly(args, want)
	if kind == LibraryKind && common.ShouldSetVisibility(w.args) {
		want.SetAttr("visibility", []string{"//visibility:public"})
	}
	return want, nil
}

func makeRule(kind, name, main string, srcs []string) *rule.Rule {
	r := rule.NewRule(kind, name)
	r.SetAttr("main", main)
	if len(srcs) > 0 {
		r.SetAttr("srcs", srcs)
	}
	return r
}

func (w writtenRules) noticeKept(result language.GenerateResult) {
	if w.args.File == nil {
		return
	}
	entries := common.NewEntries(w.args, zigKinds)
	changed := slices.Concat(result.Gen, result.Empty)
	for _, r := range w.args.File.Rules {
		main := r.AttrString("main")
		if r.Kind() != LibraryKind || main == "" || r.ShouldKeep() && !entries.Gone(main) || slices.ContainsFunc(changed, func(c *rule.Rule) bool { return c.Kind() == LibraryKind && c.Name() == r.Name() }) {
			continue
		}
		file := "main file " + path.Join(w.args.Rel, main)
		switch {
		case w.generated(r) && w.runs(r):
			common.NoticeStays(w.args.File, r, file+" is now a program, and dx did not write the target as it is")
		case entries.Gone(main) && common.HasSourceOnDisk(w.args, r):
			common.NoticeBroken(w.args.File, r, file+" does not exist")
		}
	}
}

func (s span) released(r *rule.Rule) map[string]bool {
	folders := make(map[string]bool)
	srcs, literal := r.Attr("srcs").(*build.ListExpr)
	if !literal || common.KeptAttr(r, "srcs") {
		return folders
	}
	for _, item := range srcs.List {
		src, isString := item.(*build.StringExpr)
		if !isString || rule.ShouldKeep(item) || !isSupported(src.Value) || !strings.Contains(src.Value, "/") {
			continue
		}
		if in := path.Dir(src.Value); !s.joined(in) {
			folders[in] = true
		}
	}
	return folders
}

func (s span) joined(folder string) bool {
	_, joined := s.folders[folder]
	return joined
}

func heldEntries(args language.GenerateArgs) map[string]common.HeldEntries {
	held := make(map[string]common.HeldEntries)
	if !rewrites(args.Config, args.File) {
		return held
	}
	defer common.OriginalKinds(args, zigKinds)()
	settled := settledOf(args.Config, args.Rel)
	rules, s := rulesOf(args), spanOf(settled.config, args.Rel)
	changing := slices.DeleteFunc(slices.Clone(args.File.Rules), func(r *rule.Rule) bool {
		return !rules.named(r) || !rules.lost(r) && !rules.runs(r) && len(s.released(r)) == 0
	})
	if len(changing) == 0 || settled.refused {
		return held
	}
	file := common.BuildFile(settled.config, args.Rel)
	common.OriginalKinds(language.GenerateArgs{Config: args.Config, File: file}, zigKinds)
	for _, r := range changing {
		listed := make(map[string]bool)
		if left := common.ExistingRule(file, r.Kind(), r.Name()); left != nil {
			for _, attr := range left.AttrKeys() {
				build.Walk(left.Attr(attr), func(x build.Expr, _ []build.Expr) {
					if entry, isString := x.(*build.StringExpr); isString {
						listed[entry.Value] = true
					}
				})
			}
		}
		held[r.Name()] = func(entry string) bool { return listed[entry] }
	}
	return held
}
