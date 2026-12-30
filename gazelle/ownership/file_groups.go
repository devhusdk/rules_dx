package ownership

import (
	"io/fs"
	"maps"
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

const (
	fileGroupKind    = "filegroup"
	typesSourcesKind = "javascript_types_sources"
)

type namedFiles struct {
	files    []string
	complete bool
}

type fileGroup struct {
	kind    string
	name    string
	attr    string
	targets map[string]string
	names   func(base string) bool
	named   func(l *leftovers, file string) namedFiles
	lists   func(base string) bool
}

var (
	linkedFiles = fileGroup{kind: fileGroupKind, name: "markdown_linked_files", attr: "links", targets: pageTargets, names: isPage, named: (*leftovers).linksOf, lists: func(string) bool { return true }}
	schemaFiles = fileGroup{kind: fileGroupKind, name: "schema_linked_files", attr: "schemas", targets: schemaTargets, names: canNameSchema, named: (*leftovers).groupableSchemasOf, lists: isSchema}
	// Why: a script reads its files from the output tree, and only a JavaScript rule copies the files of another package there.
	importedFiles = fileGroup{kind: typesSourcesKind, name: common.ImportedFilesName, attr: "data", names: common.ImportsFiles, named: (*leftovers).importsOf, lists: func(string) bool { return false }}
	fileGroups    = []fileGroup{linkedFiles, schemaFiles, importedFiles}
)

type groupPlan struct {
	group   fileGroup
	entries *common.Entries
	from    label.Label
	files   []string
	byHand  map[string]bool
	known   bool
}

func (l *leftovers) newGroupPlan(group fileGroup, entries *common.Entries, existing *rule.Rule) *groupPlan {
	plan := &groupPlan{group: group, entries: entries, from: label.New(l.args.Config.RepoName, l.args.Rel, ""), byHand: make(map[string]bool), known: true}
	if existing != nil {
		plan.known = onlyFiles(entries, existing.Attr("srcs"))
		plan.byHand = writtenByHand(l.args.Config, plan.from, l.args.File, existing.Attr(group.attr), group.name)
	}
	return plan
}

func (p *groupPlan) list(files map[string]bool) {
	p.files = slices.DeleteFunc(slices.Sorted(maps.Keys(files)), func(file string) bool { return p.byHand[file] })
}

func (p *groupPlan) labels(c *config.Config) (listed []string, grouped map[string]bool) {
	grouped = make(map[string]bool)
	for _, file := range p.files {
		pkg, found := packageHolding(c, file)
		name := nameIn(pkg, file)
		switch {
		case pkg == p.from.Pkg:
			listed = append(listed, name)
		case found && slices.Contains(groupedFiles(c, p.group, pkg), name):
			listed = append(listed, label.New("", pkg, p.group.name).String())
			grouped[file] = true
		}
	}
	slices.Sort(listed)
	return slices.Compact(listed), grouped
}

func (p *groupPlan) staleGroup(target label.Label) bool {
	return p.known && target.Repo == "" && target.Name == p.group.name && (p.group.targets == nil || target.Pkg != p.from.Pkg)
}

func (p *groupPlan) outsidePackage(c *config.Config, target label.Label) bool {
	file := path.Join(target.Pkg, target.Name)
	pkg, _ := packageHolding(c, file)
	return target.Repo == "" && target.Pkg == p.from.Pkg && pkg != target.Pkg && common.IsFile(c, file)
}

func (p *groupPlan) resolve(c *config.Config, r *rule.Rule) {
	listed, grouped := p.labels(c)
	p.entries.Set(r, p.group.attr, listed, func(entry string, kind common.EntryKind) bool {
		target := common.CanonicalLabel(p.from, entry)
		switch {
		case target.Repo != "":
			return false
		case kind == common.LabelEntry:
			return grouped[path.Join(target.Pkg, target.Name)] || p.staleGroup(target)
		}
		return kind == common.FileEntry && p.outsidePackage(c, target) || p.known && (kind == common.MissingEntry || kind == common.FileEntry && p.group.lists(target.Name))
	})
}

func generatedGroups(c *config.Config, group string) map[string][]string {
	return common.Cached(c, "file group", group, func() map[string][]string { return make(map[string][]string) })
}

func groupedFiles(c *config.Config, group fileGroup, pkg string) []string {
	if files, finished := generatedGroups(c, group.name)[pkg]; finished {
		return files
	}
	return writtenGroup(c, group, pkg)
}

func filesAttr(kind string) string {
	if kind == typesSourcesKind {
		return "data"
	}
	return "srcs"
}

func writtenGroup(c *config.Config, group fileGroup, pkg string) []string {
	file := common.BuildFile(c, pkg)
	if existing := common.ExistingRule(file, group.kind, group.name); existing != nil {
		return common.LocalSources(file, existing, filesAttr(group.kind))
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
			for _, name := range common.LocalSources(file, r, filesAttr(r.Kind())) {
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
	l.dropShadowedFiles(merged.OtherGen, shadowed)
	for _, group := range fileGroups {
		taken := nameTaken(rules, group)
		var files []string
		if !taken && len(rules) > 0 && !inNestedWorkspace(l.args.Config, l.args.Rel) {
			files = slices.DeleteFunc(l.members(group), func(name string) bool { return shadowed[name] })
		}
		switch {
		case len(files) > 0:
			r := rule.NewRule(group.kind, group.name)
			entries.SetInherited(r, filesAttr(group.kind), nil, files, func(_ string, kind common.EntryKind) bool {
				return kind == common.FileEntry || kind == common.MissingEntry
			})
			r.SetAttr("visibility", []string{"//visibility:public"})
			files = common.LocalSources(merged.File, r, filesAttr(group.kind))
			result.Gen, result.Imports = append(result.Gen, r), append(result.Imports, nil)
		case !taken && common.ExistingRule(l.args.File, group.kind, group.name) != nil:
			result.Empty = append(result.Empty, rule.NewRule(group.kind, group.name))
		}
		generatedGroups(l.args.Config, group.name)[l.args.Rel] = files
	}
	return result
}

func nameTaken(rules []*rule.Rule, group fileGroup) bool {
	return slices.ContainsFunc(rules, func(r *rule.Rule) bool { return r.Name() == group.name && r.Kind() != group.kind })
}

func (l *leftovers) ownFile(file string) (string, bool) {
	name := strings.TrimPrefix(file, l.args.Rel+"/")
	if l.args.Rel != "" && name == file {
		return "", false
	}
	return name, !l.anyFolder(name, l.packaged)
}

func (l *leftovers) members(group fileGroup) []string {
	named := l.namedInRepository(group)
	members := make(map[string]bool)
	for file, users := range named.users {
		if name, own := l.ownFile(file); own && slices.ContainsFunc(users, func(user string) bool { return l.needsGroup(group, user) }) {
			members[name] = true
		}
	}
	if !named.complete {
		for _, name := range writtenGroup(l.args.Config, group, l.args.Rel) {
			if _, own := l.ownFile(path.Join(l.args.Rel, name)); own && common.IsFile(l.args.Config, path.Join(l.args.Rel, name)) {
				members[name] = true
			}
		}
	}
	return slices.Sorted(maps.Keys(members))
}

func (l *leftovers) needsGroup(group fileGroup, user string) bool {
	byHand := l.listedByHand(group, user)
	_, own := l.ownFile(user)
	return slices.Contains(byHand.groups, l.args.Rel) || !own && !byHand.listed
}

type handListing struct {
	listed bool
	groups []string
}

func (l *leftovers) listedByHand(group fileGroup, user string) handListing {
	return common.Cached(l.args.Config, "by hand for "+group.name, user, func() handListing {
		var listing handListing
		pkg, found := packageHolding(l.args.Config, user)
		file := common.BuildFile(l.args.Config, pkg)
		if !found || file == nil {
			return listing
		}
		from := label.New(l.args.Config.RepoName, pkg, "")
		for _, r := range file.Rules {
			target := group.targets[r.Kind()]
			if target == "" || r.Name() == target || common.IsConfigLibrary(r) || !slices.Contains(common.LocalSources(file, r, "srcs"), nameIn(pkg, user)) {
				continue
			}
			listing.listed = true
			for _, entry := range common.ExprSources(file, r.Attr(group.attr)) {
				if used := common.CanonicalLabel(from, entry); used.Repo == "" && used.Name == group.name {
					listing.groups = append(listing.groups, used.Pkg)
				}
			}
		}
		return listing
	})
}

type repositoryNames struct {
	users    map[string][]string
	complete bool
}

func (l *leftovers) namedInRepository(group fileGroup) repositoryNames {
	c := l.args.Config
	return common.Cached(c, "named in repository", group.name, func() repositoryNames {
		found := repositoryNames{users: make(map[string][]string), complete: true}
		walked := l.walkRepository(group.names, func(rel string) {
			named := group.named(l, rel)
			found.complete = found.complete && named.complete
			for _, file := range named.files {
				found.users[file] = append(found.users[file], rel)
			}
		})
		found.complete = found.complete && walked
		return found
	})
}

func (l *leftovers) walkRepository(names func(base string) bool, visit func(rel string)) (complete bool) {
	c := l.args.Config
	complete = true
	err := common.WalkDir(c, "", func(rel string, d fs.DirEntry, err error) error {
		switch {
		case err != nil:
			common.NoteSkipped(languageName, rel, err)
			complete = false
		case d.IsDir():
			if rel != "" && (path.Base(rel) == ".git" || l.foreign(rel) || common.Excluded(c, rel) || l.gitIgnored(rel, true)) {
				return fs.SkipDir
			}
		case d.Type().IsRegular() && names(d.Name()) && !common.LeftAlone(rel) && !common.Excluded(c, rel) && !l.gitIgnored(rel, false):
			visit(rel)
		}
		return nil
	})
	if err != nil {
		common.NoteSkipped(languageName, "", err)
		complete = false
	}
	return complete
}

func (l *leftovers) canGroup(group fileGroup, file string) bool {
	c := l.args.Config
	pkg, found := packageHolding(c, file)
	switch {
	case !found:
		return false
	case !common.InRun(c, pkg) || !generatesIn(c, pkg):
		return slices.Contains(writtenGroup(c, group, pkg), nameIn(pkg, file))
	}
	build := common.BuildFile(c, pkg)
	return l.groupable(file) && (build == nil || !nameTaken(build.Rules, group))
}

func (l *leftovers) groupable(file string) bool {
	return !common.Excluded(l.args.Config, file) && !l.gitIgnored(file, false) && !l.bazelIgnored(file)
}

func generatesIn(c *config.Config, pkg string) bool {
	return common.Cached(c, "generates in", pkg, func() bool {
		if file := common.BuildFile(c, pkg); file != nil && slices.ContainsFunc(file.Directives, func(d rule.Directive) bool { return d.Key == "ignore" }) {
			return false
		}
		for dir := range common.Ancestors(pkg) {
			file := common.BuildFile(c, dir)
			if file == nil {
				continue
			}
			for _, d := range slices.Backward(file.Directives) {
				if d.Key == "lang" {
					return d.Value == "" || slices.Contains(strings.Split(d.Value, ","), languageName)
				}
			}
		}
		return true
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
