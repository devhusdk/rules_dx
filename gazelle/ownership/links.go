package ownership

import (
	"bytes"
	"io/fs"
	"maps"
	"net/url"
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/buildtools/build"
	"github.com/pelletier/go-toml/v2"
	"github.com/yuin/goldmark/ast"
	"github.com/yuin/goldmark/parser"
	"github.com/yuin/goldmark/text"
	"github.com/yuin/goldmark/util"
	"golang.org/x/net/html"
)

const (
	markdownKind = "markdown_library"
	markdownName = "markdown_files"

	htmlKind = "html_library"
	htmlName = "html_files"

	mdxKind = "mdx_library"

	asciidocKind = "asciidoc_library"
	asciidocName = "asciidoc"

	rstKind = "rst_library"
	rstName = "rst"

	siteRootAttr  = "site_root"
	lycheeConfig  = "lychee.toml"
	directoryPage = "index.html"

	linkedFilesKind = "filegroup"
	linkedFilesName = "markdown_linked_files"

	linkPlanKey = "dx_link_plan"
)

var isMarkdown = isLeftover("markdown")

func isMDX(name string) bool { return common.HasExt(name, []string{".mdx"}) }

var pageTargets = map[string]string{asciidocKind: asciidocName, htmlKind: htmlName, markdownKind: markdownName, rstKind: rstName}

var pageKinds = map[string]func(string) bool{asciidocKind: isAsciiDoc, htmlKind: isHTML, markdownKind: isMarkdown, mdxKind: isMDX, rstKind: isRst}

func isPage(name string) bool {
	for _, lists := range pageKinds {
		if lists(name) {
			return true
		}
	}
	return false
}

func linkedGroups(c *config.Config) map[string][]string {
	return common.Cached(c, "markdown linked files", "", func() map[string][]string { return make(map[string][]string) })
}

func linkedGroup(c *config.Config, pkg string) []string {
	if group, finished := linkedGroups(c)[pkg]; finished {
		return group
	}
	file := common.BuildFile(c, pkg)
	if existing := common.ExistingRule(file, linkedFilesKind, linkedFilesName); existing != nil {
		return common.LocalSources(file, existing, "srcs")
	}
	return nil
}

type linkPlan struct {
	entries *common.Entries
	from    label.Label
	files   []string
	byHand  map[string]bool
	known   bool
}

func (l *leftovers) planLinks(r *rule.Rule, srcs []string) {
	kinds := map[string]rule.KindInfo{r.Kind(): common.LibraryKindInfo()}
	plan := &linkPlan{entries: common.NewEntries(l.args, kinds), from: label.New(l.args.Config.RepoName, l.args.Rel, ""), byHand: make(map[string]bool), known: true}
	checked := make(map[string]bool)
	for _, src := range srcs {
		checked[path.Join(l.args.Rel, src)] = true
	}
	if existing := common.ExistingRule(l.args.File, r.Kind(), r.Name()); existing != nil {
		for _, entry := range common.ExprSources(l.args.File, existing.Attr("srcs")) {
			if file := common.CanonicalLabel(plan.from, entry); file.Repo == "" {
				checked[path.Join(file.Pkg, file.Name)] = true
			}
		}
		plan.known = onlyFiles(plan.entries, existing.Attr("srcs"))
		plan.readLinks(l.args.Config, l.args.File, existing.Attr("links"))
	}
	maps.Copy(plan.byHand, checked)
	linked := make(map[string]bool)
	for source := range checked {
		for _, file := range l.linksOf(source) {
			linked[file] = true
		}
	}
	plan.files = slices.DeleteFunc(slices.Sorted(maps.Keys(linked)), func(file string) bool { return plan.byHand[file] })
	r.SetPrivateAttr(linkPlanKey, plan)
	common.WhenResolved(r, func(c *config.Config) { plan.resolve(c, r) })
}

func (p *linkPlan) readLinks(c *config.Config, file *rule.File, links build.Expr) {
	list, literal := links.(*build.ListExpr)
	for _, entry := range common.ExprSources(file, links) {
		target := common.CanonicalLabel(p.from, entry)
		if target.Repo != "" || target.Name == linkedFilesName {
			continue
		}
		if !literal || slices.ContainsFunc(list.List, func(item build.Expr) bool {
			written, ok := item.(*build.StringExpr)
			return ok && written.Value == entry && rule.ShouldKeep(item)
		}) {
			p.byHand[path.Join(target.Pkg, target.Name)] = true
		}
		written := common.BuildFile(c, target.Pkg)
		if written == nil {
			continue
		}
		for _, r := range written.Rules {
			if r.Name() == target.Name {
				for _, name := range common.LocalSources(written, r, "srcs") {
					p.byHand[path.Join(target.Pkg, name)] = true
				}
			}
		}
	}
}

func (p *linkPlan) resolve(c *config.Config, r *rule.Rule) {
	var links []string
	grouped := make(map[string]bool)
	for _, file := range p.files {
		pkg, found := packageHolding(c, file)
		name := strings.TrimPrefix(strings.TrimPrefix(file, pkg), "/")
		if found && pkg == p.from.Pkg {
			links = append(links, name)
			continue
		}
		group := linkedGroup(c, pkg)
		if !found || grouped[file] || !slices.Contains(group, name) || slices.ContainsFunc(group, func(member string) bool { return p.byHand[path.Join(pkg, member)] }) {
			continue
		}
		links = append(links, label.New("", pkg, linkedFilesName).String())
		for _, member := range group {
			grouped[path.Join(pkg, member)] = true
		}
	}
	slices.Sort(links)
	p.entries.Set(r, "links", links, func(entry string, kind common.EntryKind) bool {
		target := common.CanonicalLabel(p.from, entry)
		switch {
		case kind == common.FileEntry || kind == common.MissingEntry:
			return p.known
		case kind != common.LabelEntry || target.Repo != "" || target.Pkg == p.from.Pkg:
			return false
		}
		return grouped[path.Join(target.Pkg, target.Name)] || p.known && target.Name == linkedFilesName
	})
}

func (l *leftovers) addLinkedFiles(merged language.GenerateArgs, entries *common.Entries, result language.GenerateResult) language.GenerateResult {
	rules := common.MergedRules(merged)
	shadowed := common.RuleOutputs(rules...)
	taken := false
	for _, r := range rules {
		shadowed[r.Name()] = true
		taken = taken || r.Name() == linkedFilesName && r.Kind() != linkedFilesKind
	}
	for _, r := range merged.OtherGen {
		if plan := common.As[*linkPlan](r.PrivateAttr(linkPlanKey)); plan != nil {
			plan.files = slices.DeleteFunc(plan.files, func(file string) bool {
				name, own := l.ownFile(file)
				return own && shadowed[name]
			})
		}
	}
	var files []string
	if !taken && len(rules) > 0 && !inNestedWorkspace(l.args.Config, l.args.Rel) {
		for _, file := range l.linkedFromElsewhere() {
			if name, own := l.ownFile(file); own && !shadowed[name] {
				files = append(files, name)
			}
		}
	}
	linkedGroups(l.args.Config)[l.args.Rel] = files
	switch {
	case len(files) > 0:
		r := rule.NewRule(linkedFilesKind, linkedFilesName)
		entries.SetInherited(r, "srcs", nil, files, func(_ string, kind common.EntryKind) bool {
			return kind == common.FileEntry || kind == common.MissingEntry
		})
		r.SetAttr("visibility", []string{"//visibility:public"})
		linkedGroups(l.args.Config)[l.args.Rel] = common.LocalSources(merged.File, r, "srcs")
		result.Gen, result.Imports = append(result.Gen, r), append(result.Imports, nil)
	case !taken && common.ExistingRule(l.args.File, linkedFilesKind, linkedFilesName) != nil:
		result.Empty = append(result.Empty, rule.NewRule(linkedFilesKind, linkedFilesName))
	}
	return result
}

func (l *leftovers) ownFile(file string) (string, bool) {
	name := strings.TrimPrefix(file, l.args.Rel+"/")
	if l.args.Rel != "" && name == file {
		return "", false
	}
	return name, !l.anyFolder(name, l.packaged)
}

func (l *leftovers) linkedFromElsewhere() []string {
	var linked []string
	for file, pages := range l.repositoryLinks() {
		if slices.ContainsFunc(pages, func(page string) bool {
			_, own := l.ownFile(page)
			return !own && !l.listedByHand(page)
		}) {
			linked = append(linked, file)
		}
	}
	slices.Sort(linked)
	return linked
}

func (l *leftovers) listedByHand(page string) bool {
	return common.Cached(l.args.Config, "markdown by hand", page, func() bool {
		pkg, found := packageHolding(l.args.Config, page)
		file := common.BuildFile(l.args.Config, pkg)
		if !found || file == nil {
			return false
		}
		name := strings.TrimPrefix(strings.TrimPrefix(page, pkg), "/")
		return slices.ContainsFunc(file.Rules, func(r *rule.Rule) bool {
			target := pageTargets[r.Kind()]
			return target != "" && r.Name() != target && slices.Contains(common.LocalSources(file, r, "srcs"), name)
		})
	})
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

func (l *leftovers) repositoryLinks() map[string][]string {
	c := l.args.Config
	return common.Cached(c, "markdown links", "", func() map[string][]string {
		pages := make(map[string][]string)
		err := common.WalkDir(c, "", func(rel string, d fs.DirEntry, err error) error {
			switch {
			case err != nil:
				common.NoteSkipped(languageName, rel, err)
			case d.IsDir():
				if rel != "" && (l.closed(rel) || common.Excluded(c, rel) || l.gitIgnored(rel, true)) {
					return fs.SkipDir
				}
			case d.Type().IsRegular() && isPage(d.Name()) && !common.LeftAlone(rel) && !common.Excluded(c, rel) && !l.gitIgnored(rel, false):
				for _, file := range l.linksOf(rel) {
					pages[file] = append(pages[file], rel)
				}
			}
			return nil
		})
		if err != nil {
			common.NoteSkipped(languageName, "", err)
		}
		return pages
	})
}

func (l *leftovers) gitIgnored(rel string, dir bool) bool {
	return common.GitIgnored(l.args.Config, rel, dir, languageName, l.rep.Fail)
}

func (l *leftovers) linksOf(page string) []string {
	if !isPage(path.Base(page)) {
		return nil
	}
	c := l.args.Config
	return common.Cached(c, "links of", page, func() []string {
		data, err := common.ReadOptional(filepath.Join(c.RepoRoot, filepath.FromSlash(page)))
		if err != nil {
			common.NoteSkipped(languageName, page, err)
			return nil
		}
		var links []string
		name := path.Base(page)
		isMarkup := isAsciiDoc(name) || isRst(name)
		switch {
		case isAsciiDoc(name):
			links = asciidocLinks(string(data))
		case isRst(name):
			links = rstLinks(string(data))
		case !isHTML(name):
			links = markdownLinks(data)
		case !hasTemplateTag(data):
			links = htmlLinks(data)
		}
		var files []string
		root := siteRoot(c, page)
		for _, link := range links {
			file, inside := linkedPath(page, link, root)
			if index := path.Join(file, directoryPage); inside && isHTML(name) && common.IsFile(c, index) {
				file = index
			}
			if inside && isMarkup && !common.IsFile(c, file) {
				file = sourceOf(c, file)
			}
			if inside && !slices.Contains(files, file) && common.IsFile(c, file) && !l.gitIgnored(file, false) && !l.bazelIgnored(file) {
				files = append(files, file)
			}
		}
		return files
	})
}

func (l *leftovers) bazelIgnored(file string) bool {
	for dir := range common.Parents(file) {
		if l.ignored.Has(dir) {
			return true
		}
	}
	return false
}

const noSiteRoot = ".."

func siteRoot(c *config.Config, page string) string {
	declared := declaredSiteRoot(c, page)
	if declared == "" && !isMarkdown(path.Base(page)) {
		if declared = configuredSiteRoot(c, page); declared == "" {
			return noSiteRoot
		}
	}
	if path.IsAbs(declared) {
		return noSiteRoot
	}
	return path.Clean(declared)
}

func declaredSiteRoot(c *config.Config, page string) string {
	pkg, found := packageHolding(c, page)
	file := common.BuildFile(c, pkg)
	if !found || file == nil {
		return ""
	}
	name := strings.TrimPrefix(strings.TrimPrefix(page, pkg), "/")
	var declared string
	for _, r := range file.Rules {
		switch {
		case pageKinds[r.Kind()] == nil:
		case slices.Contains(common.LocalSources(file, r, "srcs"), name):
			return r.AttrString(siteRootAttr)
		case r.Name() == pageTargets[r.Kind()] && pageKinds[r.Kind()](path.Base(page)):
			declared = r.AttrString(siteRootAttr)
		}
	}
	return declared
}

func configuredSiteRoot(c *config.Config, page string) string {
	for dir := range common.Parents(page) {
		name := path.Join(dir, lycheeConfig)
		if !common.IsFile(c, name) {
			continue
		}
		data, err := common.ReadOptional(filepath.Join(c.RepoRoot, filepath.FromSlash(name)))
		if err != nil {
			common.NoteSkipped(languageName, name, err)
			return ""
		}
		var settings struct {
			RootDir string `toml:"root_dir"`
		}
		if err = toml.Unmarshal(data, &settings); err != nil {
			common.NoteSkipped(languageName, name, err)
		}
		return settings.RootDir
	}
	return ""
}

func linkedPath(page, link, root string) (string, bool) {
	target, err := url.Parse(link)
	if err != nil || target.Scheme != "" || target.Host != "" || target.Path == "" || strings.ContainsAny(target.Path, ":\\") {
		return "", false
	}
	file := path.Join(path.Dir(page), target.Path)
	if path.IsAbs(target.Path) {
		file = path.Join(root, path.Clean(target.Path))
	}
	return file, file != "" && file != ".." && !strings.HasPrefix(file, "../")
}

var markdownParser = parser.NewParser(
	parser.WithBlockParsers(parser.DefaultBlockParsers()...),
	parser.WithInlineParsers(parser.DefaultInlineParsers()...),
	parser.WithParagraphTransformers(parser.DefaultParagraphTransformers()...),
)

func markdownLinks(source []byte) []string {
	var links []string
	add := func(destination []byte) {
		links = append(links, string(util.ResolveEntityNames(util.ResolveNumericReferences(util.UnescapePunctuations(destination)))))
	}
	context := parser.NewContext()
	document := markdownParser.Parse(text.NewReader(source), parser.WithContext(context))
	for _, reference := range context.References() {
		add(reference.Destination())
	}
	var markup bytes.Buffer
	collect := func(segments *text.Segments) {
		for i := range segments.Len() {
			segment := segments.At(i)
			markup.Write(segment.Value(source))
		}
	}
	if err := ast.Walk(document, func(node ast.Node, entering bool) (ast.WalkStatus, error) {
		if !entering {
			return ast.WalkContinue, nil
		}
		switch node := node.(type) {
		case *ast.Link:
			add(node.Destination)
		case *ast.Image:
			add(node.Destination)
		case *ast.RawHTML:
			collect(node.Segments)
		case *ast.HTMLBlock:
			collect(node.Lines())
			if node.HasClosure() {
				markup.Write(node.ClosureLine.Value(source))
			}
		}
		return ast.WalkContinue, nil
	}); err != nil {
		panic(err)
	}
	return append(links, htmlLinks(markup.Bytes())...)
}

func htmlLinks(markup []byte) []string {
	var links []string
	tokens := html.NewTokenizer(bytes.NewReader(markup))
	for {
		switch tokens.Next() {
		case html.ErrorToken:
			return links
		case html.StartTagToken, html.SelfClosingTagToken:
			for _, attr := range tokens.Token().Attr {
				switch attr.Key {
				case "action", "data", "href", "poster", "src":
					links = append(links, strings.TrimSpace(attr.Val))
				case "srcset":
					for candidate := range strings.SplitSeq(attr.Val, ",") {
						if words := strings.Fields(candidate); len(words) > 0 {
							links = append(links, words[0])
						}
					}
				}
			}
		}
	}
}
