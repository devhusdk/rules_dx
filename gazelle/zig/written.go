package zig

import (
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/merger"
	"github.com/bazelbuild/buildtools/build"
)

type writtenRules struct {
	args    language.GenerateArgs
	library string
	lost    func(*rule.Rule) bool
	byHand  func(*rule.Rule) bool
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
		byHand:  common.WrittenByHand(args, zigKinds),
		owners:  common.FileOwners(args, zigKinds),
	}
}

func (w writtenRules) generated(r *rule.Rule) bool {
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

func (w writtenRules) elsewhere(o common.Owner) bool {
	switch {
	case !o.Ours():
		return false
	case o.Kind == TestKind:
		return o.Attr != "main"
	}
	r := common.ExistingRule(w.args.File, o.Kind, o.Name)
	return r == nil || !w.generated(r)
}

func (w writtenRules) places(file string) bool {
	owners := w.owners.Of(file)
	if strings.Contains(file, "/") && IsTestSource(file) {
		return len(owners) == 0
	}
	return !slices.ContainsFunc(owners, func(o common.Owner) bool {
		return w.elsewhere(o) && (o.Kind != LibraryKind || !slices.ContainsFunc(owners, func(o common.Owner) bool {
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
	return w.generated(r) && (w.lost(r) || r.Kind() == LibraryKind && w.runs(r) && !w.byHand(r))
}

func (w writtenRules) noticeWithoutMain(result language.GenerateResult) {
	if w.args.File == nil {
		return
	}
	entries := common.NewEntries(w.args, zigKinds)
	changed := slices.Concat(result.Gen, result.Empty)
	for _, r := range w.args.File.Rules {
		main := r.AttrString("main")
		if r.Kind() != LibraryKind || main == "" || !entries.Gone(main) || !common.HasSourceOnDisk(w.args, r) ||
			slices.ContainsFunc(changed, func(c *rule.Rule) bool { return c.Kind() == LibraryKind && c.Name() == r.Name() }) {
			continue
		}
		common.NoticeBroken(w.args.File, r, "main file "+path.Join(w.args.Rel, main)+" does not exist")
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
	langs := args.Config.Langs
	if len(langs) > 0 && !slices.Contains(langs, languageName) ||
		slices.ContainsFunc(args.File.Directives, func(d rule.Directive) bool { return d.Key == "ignore" }) {
		return held
	}
	defer common.OriginalKinds(args, zigKinds)()
	rules, s := rulesOf(args), spanOf(args.Config, args.Rel)
	changing := slices.DeleteFunc(slices.Clone(args.File.Rules), func(r *rule.Rule) bool {
		return !rules.generated(r) || !rules.stale(r) && len(s.released(r)) == 0
	})
	if len(changing) == 0 {
		return held
	}
	file, ok := rewritten(args.Config, args.Rel)
	if !ok {
		return held
	}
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

func rewritten(c *config.Config, rel string) (*rule.File, bool) {
	file := common.BuildFile(c, rel)
	files, err := listFiles(c, rel, ".")
	if file == nil || err != nil {
		return nil, false
	}
	args := language.GenerateArgs{Config: c, Dir: filepath.Join(c.RepoRoot, filepath.FromSlash(rel)), Rel: rel, File: file, RegularFiles: files}
	common.OriginalKinds(args, zigKinds)
	result, errs := common.MustAs[*zigLang](NewLanguage()).Finish(args, generateRules)
	if len(errs) > 0 {
		return nil, false
	}
	merger.MergeFile(file, result.Empty, result.Gen, merger.PreResolve, zigKinds, nil)
	return file, true
}
