package zig

import (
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
	return writtenRules{args, library, common.LostProgram(args, zigKinds), common.FileOwners(args, zigKinds)}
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

func (w writtenRules) stale(r *rule.Rule) bool { return w.generated(r) && w.lost(r) }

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
	if langs := args.Config.Langs; len(langs) > 0 && !slices.Contains(langs, languageName) {
		return held
	}
	defer common.OriginalKinds(args, zigKinds)()
	rules := rulesOf(args)
	entries := common.NewEntries(args, zigKinds)
	for _, r := range args.File.Rules {
		if !rules.generated(r) || r.ShouldKeep() {
			continue
		}
		if rules.stale(r) {
			held[r.Name()] = func(string, build.Expr) bool { return false }
			continue
		}
		s := spanOf(args.Config, args.Rel)
		if r.Kind() == LibraryKind && !s.rooted && entries.Gone(r.AttrString("main")) {
			continue
		}
		released := s.released(r)
		held[r.Name()] = func(attr string, item build.Expr) bool {
			src, isString := item.(*build.StringExpr)
			return !isString || attr != "srcs" && attr != "extra_srcs" || common.KeptAttr(r, attr) || rule.ShouldKeep(item) || !released[path.Dir(src.Value)]
		}
	}
	return held
}
