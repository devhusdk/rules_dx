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

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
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
	publicDirAttr = "public_dir"
	builderAttr   = "site_builder"
	sphinxConfig  = "conf.py"
	javadocPage   = "src/main/javadoc/overview.html"
	lycheeConfig  = "lychee.toml"
	directoryPage = "index.html"
	nodeManifest  = "package.json"
	publicFolder  = "public"
	sourceFolder  = "src"

	groupPlanKey = "dx_group_plan"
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

func (l *leftovers) planLinks(r *rule.Rule, srcs []string) {
	plan := l.planNamed(linkedFiles, r, srcs)
	common.WhenResolved(r, func(c *config.Config) { plan.resolve(c, r) })
}

func (l *leftovers) planNamed(group fileGroup, r *rule.Rule, srcs []string, also ...string) *groupPlan {
	entries := common.NewEntries(l.args, map[string]rule.KindInfo{r.Kind(): common.LibraryKindInfo()})
	existing := common.ExistingRule(l.args.File, r.Kind(), r.Name())
	plan := l.newGroupPlan(group, entries, existing)
	checked := make(map[string]bool)
	for _, src := range srcs {
		checked[path.Join(l.args.Rel, src)] = true
	}
	if existing != nil {
		for _, entry := range common.ExprSources(l.args.File, existing.Attr("srcs")) {
			if file := common.CanonicalLabel(plan.from, entry); file.Repo == "" {
				checked[path.Join(file.Pkg, file.Name)] = true
			}
		}
	}
	maps.Copy(plan.byHand, checked)
	needed := make(map[string]bool)
	for _, file := range also {
		needed[file] = true
	}
	for source := range checked {
		named := group.named(l, source)
		plan.known = plan.known && named.complete
		for _, file := range named.files {
			needed[file] = true
		}
	}
	plan.list(needed)
	if root, public := l.servedFolders(checked); root != "" {
		r.SetAttr(siteRootAttr, root)
		if public != "" {
			r.SetAttr(publicDirAttr, public)
		}
	}
	if builder := l.siteBuilder(r.Kind(), checked); builder != "" {
		r.SetAttr(builderAttr, builder)
	}
	r.SetPrivateAttr(groupPlanKey, plan)
	return plan
}

func (l *leftovers) servedFolders(pages map[string]bool) (root, public string) {
	for _, page := range slices.Sorted(maps.Keys(pages)) {
		if !isPage(path.Base(page)) {
			continue
		}
		served := l.linkedPage(page).served
		if served.root == "" {
			continue
		}
		if root != "" && root != served.root {
			return "", ""
		}
		root, public = served.root, max(public, served.public)
	}
	return root, public
}

func (l *leftovers) siteBuilder(kind string, pages map[string]bool) string {
	for page := range pages {
		switch {
		case kind == htmlKind && (page == javadocPage || strings.HasSuffix(page, "/"+javadocPage)):
			return "javadoc"
		case kind == markdownKind && isMarkdown(path.Base(page)) && builtBySphinx(l.args.Config, page):
			return "sphinx"
		}
	}
	return ""
}

func builtBySphinx(c *config.Config, page string) bool {
	for dir := range common.Parents(page) {
		name := path.Join(dir, sphinxConfig)
		if !common.IsFile(c, name) {
			continue
		}
		data, err := common.ReadOptional(filepath.Join(c.RepoRoot, filepath.FromSlash(name)))
		if err != nil {
			common.NoteSkipped(languageName, name, err)
		}
		return bytes.Contains(data, []byte("myst_parser")) || bytes.Contains(data, []byte("myst_nb"))
	}
	return false
}

func (l *leftovers) dropShadowedFiles(gen []*rule.Rule, shadowed map[string]bool) {
	for _, r := range gen {
		if plan := common.As[*groupPlan](r.PrivateAttr(groupPlanKey)); plan != nil {
			plan.files = slices.DeleteFunc(plan.files, func(file string) bool {
				name, own := l.ownFile(file)
				return own && shadowed[name]
			})
		}
	}
}

type servedSite struct{ root, public string }

type linkedPage struct {
	named  namedFiles
	served servedSite
}

func (l *leftovers) linksOf(page string) namedFiles {
	if !isPage(path.Base(page)) {
		return namedFiles{complete: true}
	}
	return l.linkedPage(page).named
}

func (l *leftovers) linkedPage(page string) linkedPage {
	c := l.args.Config
	return common.Cached(c, "links of", page, func() linkedPage {
		data, err := common.ReadOptional(filepath.Join(c.RepoRoot, filepath.FromSlash(page)))
		if err != nil {
			common.NoteSkipped(languageName, page, err)
			return linkedPage{}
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
		var served servedSite
		root, complete := siteRoot(c, page)
		public, inferred := "", ""
		if isHTML(name) || isMDX(name) {
			public = publicDir(c, page)
			if root == noSiteRoot && public != "" && declaredAttr(c, page, siteRootAttr) == "" {
				inferred = inferredRoot(c, path.Dir(public))
				root = inferred
			}
		}
		for _, link := range links {
			file, inside := linkedPath(page, link, root)
			if inside && inferred != "" && strings.HasPrefix(link, "/") {
				served.root = inferred
			}
			if index := path.Join(file, directoryPage); inside && isHTML(name) && common.IsFile(c, index) {
				file = index
			}
			if inside && public != "" && !common.IsFile(c, file) {
				if held, found := publicFile(c, public, root, file); found {
					file = held
					served = servedSite{root, public}
				}
			}
			if inside && isMarkup && !common.IsFile(c, file) {
				file = sourceOf(c, file)
			}
			if inside && !common.IsFile(c, file) && common.Exists(c, file) && !strings.HasPrefix(page, file+"/") && file != "." {
				held, walkErr := l.folderFile(file)
				if walkErr != nil {
					common.NoteSkipped(languageName, file, walkErr)
					complete = false
				}
				file = held
			}
			if inside && !slices.Contains(files, file) && l.linkable(file) {
				files = append(files, file)
			}
		}
		return linkedPage{namedFiles{files, complete}, served}
	})
}

func publicDir(c *config.Config, page string) string {
	if declared := declaredAttr(c, page, publicDirAttr); declared != "" {
		return path.Clean(declared)
	}
	for dir := range common.Parents(page) {
		if !common.IsFile(c, path.Join(dir, nodeManifest)) {
			continue
		}
		if folder := path.Join(dir, publicFolder); common.Exists(c, folder) && !common.IsFile(c, folder) {
			return folder
		}
		break
	}
	return ""
}

func inferredRoot(c *config.Config, project string) string {
	nested := path.Join(project, sourceFolder)
	if common.IsFile(c, path.Join(nested, directoryPage)) && !common.IsFile(c, path.Join(project, directoryPage)) {
		return nested
	}
	return path.Clean(project)
}

func publicFile(c *config.Config, public, root, file string) (string, bool) {
	served, inside := file, true
	if root != "." {
		served, inside = strings.CutPrefix(file, root+"/")
	}
	held := path.Join(public, served)
	return held, inside && root != noSiteRoot && common.IsFile(c, held)
}

const folderPage = "README.md"

func (l *leftovers) linkable(file string) bool {
	return common.IsFile(l.args.Config, file) && !l.gitIgnored(file, false) && !l.bazelIgnored(file)
}

func (l *leftovers) folderFile(dir string) (held string, err error) {
	if l.gitIgnored(dir, true) {
		return "", nil
	}
	c := l.args.Config
	if readme := path.Join(dir, folderPage); l.linkable(readme) {
		return readme, nil
	}
	err = common.WalkDir(c, dir, func(name string, entry fs.DirEntry, err error) error {
		switch {
		case err != nil:
			return err
		case entry.IsDir():
			if l.gitIgnored(name, true) {
				return fs.SkipDir
			}
		case !strings.HasPrefix(path.Base(name), ".") && !slices.Contains(c.ValidBuildFileNames, path.Base(name)) && l.linkable(name):
			held = name
			return fs.SkipAll
		}
		return nil
	})
	return held, err
}

const noSiteRoot = ".."

func siteRoot(c *config.Config, page string) (root string, complete bool) {
	declared, complete := declaredAttr(c, page, siteRootAttr), true
	if declared == "" && !isMarkdown(path.Base(page)) {
		if declared, complete = configuredSiteRoot(c, page); declared == "" {
			return noSiteRoot, complete
		}
	}
	if path.IsAbs(declared) {
		return noSiteRoot, complete
	}
	return path.Clean(declared), complete
}

func declaredAttr(c *config.Config, page, attr string) string {
	pkg, found := packageHolding(c, page)
	file := common.BuildFile(c, pkg)
	if !found || file == nil {
		return ""
	}
	name := nameIn(pkg, page)
	var declared string
	for _, r := range file.Rules {
		switch {
		case pageKinds[r.Kind()] == nil:
		case slices.Contains(common.LocalSources(file, r, "srcs"), name):
			return r.AttrString(attr)
		case r.Name() == pageTargets[r.Kind()] && pageKinds[r.Kind()](path.Base(page)):
			declared = r.AttrString(attr)
		}
	}
	return declared
}

func configuredSiteRoot(c *config.Config, page string) (root string, complete bool) {
	for dir := range common.Parents(page) {
		name := path.Join(dir, lycheeConfig)
		if !common.IsFile(c, name) {
			continue
		}
		data, err := common.ReadOptional(filepath.Join(c.RepoRoot, filepath.FromSlash(name)))
		if err != nil {
			common.NoteSkipped(languageName, name, err)
			return "", false
		}
		var settings struct {
			RootDir string `toml:"root_dir"`
		}
		if err = toml.Unmarshal(data, &settings); err != nil {
			common.NoteSkipped(languageName, name, err)
		}
		return settings.RootDir, err == nil
	}
	return "", true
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
