package common

import (
	"io/fs"
	"path"
	"path/filepath"
	"slices"
	"strings"
	"unicode"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/buildtools/build"
)

const (
	ResourceFiles     = "resource_files"
	JavaLibraryKind   = "java_library"
	ResourcesAttr     = "resources"
	resourcesFolder   = "resources"
	resourceDataAttr  = "data"
	runtimeDepsAttr   = "runtime_deps"
	resourceGroupKind = "filegroup"
	javaLanguage      = "java"
)

func resourceRoot(c *config.Config, rel string) (string, bool) {
	dirs := strings.Split(rel, "/")
	for i := 0; i+2 < len(dirs); i++ {
		if dirs[i] == "src" && dirs[i+2] == resourcesFolder && hasCodeFolder(c, path.Join(dirs[:i+2]...)) {
			return path.Join(dirs[:i+3]...), true
		}
	}
	return "", false
}

func hasCodeFolder(c *config.Config, set string) bool {
	return slices.ContainsFunc(Folders(c, set), func(dir string) bool {
		name := path.Base(dir)
		return name == "java" || name == "kotlin" || name == "scala" || strings.HasPrefix(name, "scala-")
	})
}

func inResources(c *config.Config, rel string) bool {
	_, ok := resourceRoot(c, rel)
	return ok
}

func isTestSet(set string) bool {
	if set == testSourceSet || strings.HasSuffix(set, "Test") {
		return true
	}
	variant, found := strings.CutPrefix(set, testSourceSet)
	return found && !strings.HasPrefix(set, testFixtures) && variant != "" && unicode.IsUpper(rune(variant[0]))
}

func holdsFile(c *config.Config, rel string, below, counts func(name string) bool) bool {
	found := false
	err := WalkDir(c, rel, func(name string, d fs.DirEntry, err error) error {
		switch {
		case err != nil:
			return err
		case d.IsDir() && name != rel && (Excluded(c, name) || !below(name)):
			return fs.SkipDir
		case !d.IsDir() && !Excluded(c, name) && counts(name):
			found = true
			return fs.SkipAll
		}
		return nil
	})
	return err == nil && found
}

func holdsResources(c *config.Config, rel string, below func(dir string) bool) bool {
	return holdsFile(c, rel, below, func(name string) bool { return !slices.Contains(c.ValidBuildFileNames, path.Base(name)) })
}

func hasResources(r *rule.Rule) bool {
	return r.Name() == ResourceFiles && r.Attr(ResourcesAttr) != nil
}

func resourcesWritten(file *rule.File) bool {
	return file != nil && slices.ContainsFunc(file.Rules, func(r *rule.Rule) bool {
		return !hasResources(r) && (r.Name() == ResourceFiles || r.Attr(ResourcesAttr) != nil)
	})
}

func providesResources(c *config.Config, root string) bool {
	file := BuildFile(c, root)
	if Excluded(c, root) || buildCode(c, root).found || resourcesWritten(file) {
		return false
	}
	if !InRun(c, root) || len(c.Langs) > 0 && !slices.Contains(c.Langs, javaLanguage) {
		return file != nil && slices.ContainsFunc(file.Rules, hasResources)
	}
	if _, owned := AncestorOwner(c, root); owned && file == nil {
		return false
	}
	return holdsResources(c, root, func(string) bool { return true })
}

func setResources(args language.GenerateArgs, r *rule.Rule, folder string) {
	module, set, ok := mavenModule(folder)
	if !ok {
		return
	}
	root := path.Join(module, "src", set, resourcesFolder)
	want := label.New("", root, ResourceFiles).String()
	provided := hasCodeFolder(args.Config, path.Dir(root)) && providesResources(args.Config, root)
	old := ExistingRule(args.File, r.Kind(), r.Name())
	if old == nil || old.Attr(runtimeDepsAttr) == nil {
		if provided && (old == nil || old.Attr(ResourcesAttr) == nil) {
			r.SetAttr(runtimeDepsAttr, UnionStrings(r.AttrStrings(runtimeDepsAttr), []string{want}))
		}
		return
	}
	list, literal := old.Attr(runtimeDepsAttr).(*build.ListExpr)
	if !literal || KeptAttr(old, runtimeDepsAttr) {
		return
	}
	from := label.New(args.Config.RepoName, args.Rel, "")
	names := func(item build.Expr) bool {
		written, isString := item.(*build.StringExpr)
		return isString && CanonicalLabel(from, written.Value) == CanonicalLabel(from, want)
	}
	listed := slices.ContainsFunc(list.List, names)
	switch {
	case provided && !listed && old.Attr(ResourcesAttr) == nil:
		list.List = append(list.List, &build.StringExpr{Value: want})
	case !provided && listed:
		list.List = slices.DeleteFunc(list.List, func(item build.Expr) bool { return names(item) && !rule.ShouldKeep(item) })
	default:
		return
	}
	if len(list.List) == 0 {
		old.DelAttr(runtimeDepsAttr)
		return
	}
	old.SetAttr(runtimeDepsAttr, list)
}

func finishedResourceGroups(c *config.Config) map[string]bool {
	return Cached(c, "resource files", "", func() map[string]bool { return make(map[string]bool) })
}

func resourceGlob(args language.GenerateArgs, excludes ...string) build.Expr {
	name := args.Config.DefaultBuildFileName()
	if args.File != nil {
		name = filepath.Base(args.File.Path)
	}
	return &build.CallExpr{X: &build.Ident{Name: "glob"}, List: []build.Expr{
		rule.ExprFromValue([]string{"**"}),
		&build.AssignExpr{LHS: &build.Ident{Name: "allow_empty"}, Op: "=", RHS: &build.Ident{Name: "True"}},
		&build.AssignExpr{LHS: &build.Ident{Name: "exclude"}, Op: "=", RHS: rule.ExprFromValue(append([]string{name}, excludes...))},
	}}
}

type replacingAttr struct{ expr build.Expr }

func (a replacingAttr) BzlExpr() build.Expr { return a.expr }

func (a replacingAttr) Merge(build.Expr) build.Expr { return a.expr }

func operands(x build.Expr) []build.Expr {
	if sum, ok := x.(*build.BinaryExpr); ok && sum.Op == "+" {
		return slices.Concat(operands(sum.X), operands(sum.Y))
	}
	return []build.Expr{x}
}

func resourceEntries(written build.Expr, group string, groups []string) build.Expr {
	var out build.Expr
	list := &build.ListExpr{}
	for _, part := range operands(written) {
		if entries, ok := part.(*build.ListExpr); ok {
			list.List = append(list.List, entries.List...)
		} else {
			out = Plus(out, part)
		}
	}
	listed := make(map[string]bool)
	list.List = slices.DeleteFunc(list.List, func(item build.Expr) bool {
		entry, ok := item.(*build.StringExpr)
		if !ok {
			return false
		}
		listed[entry.Value] = true
		return strings.HasSuffix(entry.Value, ":"+group) && !slices.Contains(groups, entry.Value) && !rule.ShouldKeep(item)
	})
	for _, group := range groups {
		if !listed[group] {
			list.List = append(list.List, &build.StringExpr{Value: group})
		}
	}
	if len(list.List) == 0 && out != nil {
		return out
	}
	return Plus(out, list)
}

func nestedGroups(c *config.Config, root, name string, finished map[string]bool) []string {
	var groups []string
	err := WalkDir(c, root, func(dir string, d fs.DirEntry, err error) error {
		if err != nil || !d.IsDir() || dir == root || !IsPackage(c, dir) {
			return err
		}
		group, done := finished[dir]
		if group || !done && ExistingRule(BuildFile(c, dir), resourceGroupKind, name) != nil {
			groups = append(groups, label.New("", dir, name).String())
		}
		return nil
	})
	if err != nil {
		return nil
	}
	return groups
}

func FinishResourceLibrary(args language.GenerateArgs, _ map[string]rule.KindInfo, _ Reporter) language.GenerateResult {
	root, ok := resourceRoot(args.Config, args.Rel)
	old := ExistingRule(args.File, JavaLibraryKind, ResourceFiles)
	switch {
	case !ok || root != args.Rel:
		return language.GenerateResult{}
	case !providesResources(args.Config, root):
		if old == nil || old.ShouldKeep() || !hasResources(old) {
			return language.GenerateResult{}
		}
		old.DelAttr(ResourcesAttr)
		return language.GenerateResult{Empty: []*rule.Rule{rule.NewRule(JavaLibraryKind, ResourceFiles)}}
	}
	attrs := []string{ResourcesAttr}
	if isTestSet(path.Base(path.Dir(root))) {
		attrs = append(attrs, resourceDataAttr)
	}
	groups := nestedGroups(args.Config, root, ResourceFiles, finishedResourceGroups(args.Config))
	r := rule.NewRule(JavaLibraryKind, ResourceFiles)
	for _, attr := range attrs {
		if old == nil || old.Attr(attr) == nil {
			r.SetAttr(attr, resourceEntries(resourceGlob(args), ResourceFiles, groups))
			continue
		}
		written := old.Attr(attr)
		r.SetAttr(attr, replacingAttr{written})
		if merged := resourceEntries(written, ResourceFiles, groups); !KeptAttr(old, attr) && !SameExpr(merged, written) {
			r.SetAttr(attr, replacingAttr{merged})
			old.SetAttr(attr, merged)
		}
	}
	return language.GenerateResult{Gen: []*rule.Rule{r}, Imports: []any{nil}}
}

func FinishResourceGroup(args language.GenerateArgs, rules []*rule.Rule) language.GenerateResult {
	c := args.Config
	root, ok := resourceRoot(c, args.Rel)
	if !ok || root == args.Rel {
		return language.GenerateResult{}
	}
	old := ExistingRule(args.File, resourceGroupKind, ResourceFiles)
	taken := slices.ContainsFunc(rules, func(r *rule.Rule) bool { return r.Name() == ResourceFiles && r.Kind() != resourceGroupKind })
	wanted := !taken && (args.File != nil || len(rules) > 0) && providesResources(c, root) && holdsResources(c, args.Rel, func(dir string) bool { return !IsPackage(c, dir) })
	finishedResourceGroups(c)[args.Rel] = wanted
	switch {
	case wanted && old == nil:
		r := rule.NewRule(resourceGroupKind, ResourceFiles)
		r.SetAttr("srcs", resourceGlob(args))
		r.SetAttr("visibility", []string{"//visibility:public"})
		return language.GenerateResult{Gen: []*rule.Rule{r}, Imports: []any{nil}}
	case !wanted && !taken && old != nil && !old.ShouldKeep():
		old.DelAttr("srcs")
		return language.GenerateResult{Empty: []*rule.Rule{rule.NewRule(resourceGroupKind, ResourceFiles)}}
	}
	return language.GenerateResult{}
}
