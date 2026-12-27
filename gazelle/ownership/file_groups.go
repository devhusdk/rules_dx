package ownership

import (
	"io/fs"
	"path"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/buildtools/build"
)

const fileGroupKind = "filegroup"

type fileGroup struct {
	name    string
	targets map[string]string
	names   func(base string) bool
	named   func(l *leftovers, file string) []string
}

var fileGroups = []fileGroup{
	{name: linkedFilesName, targets: pageTargets, names: isPage, named: (*leftovers).linksOf},
	{name: schemaFilesName, targets: schemaTargets, names: canNameSchema, named: (*leftovers).groupableSchemasOf},
}

func generatedGroups(c *config.Config, group string) map[string][]string {
	return common.Cached(c, "file group", group, func() map[string][]string { return make(map[string][]string) })
}

func groupedFiles(c *config.Config, group, pkg string) []string {
	if files, finished := generatedGroups(c, group)[pkg]; finished {
		return files
	}
	return writtenGroup(c, group, pkg)
}

func writtenGroup(c *config.Config, group, pkg string) []string {
	file := common.BuildFile(c, pkg)
	if existing := common.ExistingRule(file, fileGroupKind, group); existing != nil {
		return common.LocalSources(file, existing, "srcs")
	}
	return nil
}

func writtenByHand(c *config.Config, from label.Label, file *rule.File, entries build.Expr, group string) map[string]bool {
	byHand := make(map[string]bool)
	list, literal := entries.(*build.ListExpr)
	for _, entry := range common.ExprSources(file, entries) {
		target := common.CanonicalLabel(from, entry)
		if target.Repo != "" || target.Name == group {
			continue
		}
		if !literal || slices.ContainsFunc(list.List, func(item build.Expr) bool {
			written, ok := item.(*build.StringExpr)
			return ok && written.Value == entry && rule.ShouldKeep(item)
		}) {
			byHand[path.Join(target.Pkg, target.Name)] = true
		}
		for _, listed := range filesOf(c, target) {
			byHand[listed] = true
		}
	}
	return byHand
}

func filesOf(c *config.Config, target label.Label) []string {
	file := common.BuildFile(c, target.Pkg)
	if file == nil {
		return nil
	}
	var files []string
	for _, r := range file.Rules {
		if r.Name() == target.Name {
			for _, name := range common.LocalSources(file, r, "srcs") {
				files = append(files, path.Join(target.Pkg, name))
			}
		}
	}
	return files
}

func (l *leftovers) addFileGroups(merged language.GenerateArgs, entries *common.Entries, result language.GenerateResult) language.GenerateResult {
	rules := common.MergedRules(merged)
	shadowed := common.RuleOutputs(rules...)
	for _, r := range rules {
		shadowed[r.Name()] = true
	}
	l.dropShadowedLinks(merged.OtherGen, shadowed)
	for _, group := range fileGroups {
		taken := nameTaken(rules, group.name)
		var files []string
		if !taken && len(rules) > 0 && !inNestedWorkspace(l.args.Config, l.args.Rel) {
			for _, file := range l.namedElsewhere(group) {
				if name, own := l.ownFile(file); own && !shadowed[name] {
					files = append(files, name)
				}
			}
		}
		switch {
		case len(files) > 0:
			r := rule.NewRule(fileGroupKind, group.name)
			entries.SetInherited(r, "srcs", nil, files, func(_ string, kind common.EntryKind) bool {
				return kind == common.FileEntry || kind == common.MissingEntry
			})
			r.SetAttr("visibility", []string{"//visibility:public"})
			files = common.LocalSources(merged.File, r, "srcs")
			result.Gen, result.Imports = append(result.Gen, r), append(result.Imports, nil)
		case !taken && common.ExistingRule(l.args.File, fileGroupKind, group.name) != nil:
			result.Empty = append(result.Empty, rule.NewRule(fileGroupKind, group.name))
		}
		generatedGroups(l.args.Config, group.name)[l.args.Rel] = files
	}
	return result
}

func nameTaken(rules []*rule.Rule, group string) bool {
	return slices.ContainsFunc(rules, func(r *rule.Rule) bool { return r.Name() == group && r.Kind() != fileGroupKind })
}

func (l *leftovers) ownFile(file string) (string, bool) {
	name := strings.TrimPrefix(file, l.args.Rel+"/")
	if l.args.Rel != "" && name == file {
		return "", false
	}
	return name, !l.anyFolder(name, l.packaged)
}

func (l *leftovers) namedElsewhere(group fileGroup) []string {
	var named []string
	for file, users := range l.namedInRepository(group) {
		if slices.ContainsFunc(users, func(user string) bool {
			_, own := l.ownFile(user)
			return !own && !l.listedByHand(group, user)
		}) {
			named = append(named, file)
		}
	}
	slices.Sort(named)
	return named
}

func (l *leftovers) listedByHand(group fileGroup, user string) bool {
	return common.Cached(l.args.Config, "by hand for "+group.name, user, func() bool {
		pkg, found := packageHolding(l.args.Config, user)
		file := common.BuildFile(l.args.Config, pkg)
		if !found || file == nil {
			return false
		}
		return slices.ContainsFunc(file.Rules, func(r *rule.Rule) bool {
			target := group.targets[r.Kind()]
			return target != "" && r.Name() != target && !common.IsConfigLibrary(r) && slices.Contains(common.LocalSources(file, r, "srcs"), nameIn(pkg, user))
		})
	})
}

func (l *leftovers) namedInRepository(group fileGroup) map[string][]string {
	c := l.args.Config
	return common.Cached(c, "named in repository", group.name, func() map[string][]string {
		users := make(map[string][]string)
		err := common.WalkDir(c, "", func(rel string, d fs.DirEntry, err error) error {
			switch {
			case err != nil:
				common.NoteSkipped(languageName, rel, err)
			case d.IsDir():
				if rel != "" && (l.closed(rel) || common.Excluded(c, rel) || l.gitIgnored(rel, true)) {
					return fs.SkipDir
				}
			case d.Type().IsRegular() && group.names(d.Name()) && !common.LeftAlone(rel) && !common.Excluded(c, rel) && !l.gitIgnored(rel, false):
				for _, file := range group.named(l, rel) {
					users[file] = append(users[file], rel)
				}
			}
			return nil
		})
		if err != nil {
			common.NoteSkipped(languageName, "", err)
		}
		return users
	})
}

func nameIn(pkg, file string) string {
	return strings.TrimPrefix(strings.TrimPrefix(file, pkg), "/")
}

func packageHolding(c *config.Config, file string) (string, bool) {
	for dir := range common.Parents(file) {
		if common.IsPackage(c, dir) {
			return dir, !inNestedWorkspace(c, dir)
		}
	}
	return "", false
}

func inNestedWorkspace(c *config.Config, pkg string) bool {
	for dir := range common.Ancestors(pkg) {
		if dir != "" && slices.ContainsFunc(workspaceFiles, func(name string) bool { return common.Exists(c, path.Join(dir, name)) }) {
			return true
		}
	}
	return false
}

func (l *leftovers) gitIgnored(rel string, dir bool) bool {
	return common.GitIgnored(l.args.Config, rel, dir, languageName, l.rep.Fail)
}

func (l *leftovers) bazelIgnored(file string) bool {
	for dir := range common.Parents(file) {
		if l.ignored.Has(dir) {
			return true
		}
	}
	return false
}
