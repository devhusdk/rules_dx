package dart

import (
	"cmp"
	"errors"
	"fmt"
	"io/fs"
	"net/url"
	"os"
	"path"
	"path/filepath"
	"regexp"
	"slices"
	"strings"
	"syscall"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/buildtools/build"
)

const (
	appKind        = "flutter_app"
	webAppKind     = "flutter_web_app"
	webBundleKind  = "flutter_web_bundle"
	fontKind       = "flutter_font"
	fontFamilyKind = "flutter_font_family"

	applicationMain = "lib/main.dart"
	webPage         = "web/index.html"

	appSuffix        = "_app"
	webSuffix        = "_web"
	fontSuffix       = "_font"
	fontFamilySuffix = "_fonts"

	materialIcons  = "material_icons"
	cupertinoIcons = "cupertino_icons"

	flutterTestPackage = "flutter_test"
)

var bundleAttrs = []string{"assets", "shaders", "fonts"}

func flutterLibraryKind() rule.KindInfo {
	info := libraryKind()
	for _, attr := range bundleAttrs {
		info.MergeableAttrs[attr] = true
	}
	return info
}

func holderKind(required string, optional ...string) rule.KindInfo {
	info := rule.KindInfo{NonEmptyAttrs: map[string]bool{required: true}, MergeableAttrs: map[string]bool{required: true}}
	for _, attr := range optional {
		info.MergeableAttrs[attr] = true
	}
	return info
}

func flutterAppKind() rule.KindInfo {
	info := holderKind("main", "deps", "package")
	info.ResolveAttrs = map[string]bool{"deps": true}
	return info
}

var flutterAppKinds = map[string]rule.KindInfo{
	appKind:        flutterAppKind(),
	webAppKind:     holderKind("app"),
	fontKind:       holderKind("src", "weight", "style"),
	fontFamilyKind: holderKind("fonts", "family"),
}

var platformFolders = []struct{ folder, kind string }{{"android", "flutter_android_app"}, {"ios", "flutter_ios_app"}}

type flutterPackage struct {
	args      language.GenerateArgs
	spec      *Pubspec
	generated map[string]bool
	owners    *common.Owners
	result    language.GenerateResult
	fail      common.FailFunc
}

func (p *flutterPackage) rules(kinds ...string) []*rule.Rule {
	if p.args.File == nil {
		return nil
	}
	return slices.DeleteFunc(slices.Clone(p.args.File.Rules), func(r *rule.Rule) bool { return !slices.Contains(kinds, r.Kind()) })
}

func (p *flutterPackage) notice(cause string) {
	common.NoticeSkippedFile(path.Join(p.args.Rel, pubManifestFile), cause)
}

func (p *flutterPackage) add(r *rule.Rule, imports any) {
	p.result.Gen = append(p.result.Gen, r)
	p.result.Imports = append(p.result.Imports, imports)
}

func (p *flutterPackage) drop(kind, name string) {
	if common.ExistingRule(p.args.File, kind, name) != nil {
		p.result.Empty = append(p.result.Empty, rule.NewRule(kind, name))
	}
}

func (p *flutterPackage) taken(kind, name string) bool {
	named := func(r *rule.Rule) bool { return r.Name() == name && r.Kind() != kind }
	return p.args.File != nil && slices.ContainsFunc(p.args.File.Rules, named) || slices.ContainsFunc(p.args.OtherGen, named)
}

func (p *flutterPackage) isFile(file string) bool {
	return common.IsFile(p.args.Config, path.Join(p.args.Rel, file)) && !common.Excluded(p.args.Config, path.Join(p.args.Rel, file))
}

func shipsFiles(library *rule.Rule) bool {
	return slices.ContainsFunc(bundleAttrs, func(attr string) bool { return library.Attr(attr) != nil })
}

func (p *flutterPackage) mainShipsFiles(library *rule.Rule) bool {
	if library != nil && slices.Contains(library.AttrStrings("srcs"), applicationMain) {
		return shipsFiles(library)
	}
	return slices.ContainsFunc(p.rules(FlutterLibraryKind), func(r *rule.Rule) bool {
		return shipsFiles(r) && slices.ContainsFunc(p.owners.Of(applicationMain), func(o common.Owner) bool { return o.Kind == r.Kind() && o.Name == r.Name() })
	})
}

func (p *flutterPackage) appImports(library *rule.Rule, refs []common.ImportRef) []common.ImportRef {
	if p.mainShipsFiles(library) {
		return append(refs, common.ImportRef{Spec: path.Join(p.args.Rel, applicationMain), Root: p.spec.Name})
	}
	if slices.ContainsFunc(refs, func(ref common.ImportRef) bool { return ref.Root == p.spec.Name }) {
		return refs
	}
	return append(refs, iconRefs(p.spec)...)
}

func (p *flutterPackage) app(hasMain bool, library *rule.Rule, imports func() []common.ImportRef) {
	name, web := p.spec.Name+appSuffix, p.spec.Name+webSuffix
	written := func(r *rule.Rule) bool { return r.Name() != name && r.Name() != web }
	if !hasMain {
		p.drop(appKind, name)
		p.dropWeb(web, name)
		return
	}
	if slices.ContainsFunc(p.rules(appKind), written) {
		return
	}
	if p.taken(appKind, name) {
		common.NoticeSkippedFile(path.Join(p.args.Rel, applicationMain), "is in no "+appKind+": the name "+name+" is taken; rename that target, or add the "+appKind+" by hand")
		return
	}
	app := rule.NewRule(appKind, name)
	app.SetAttr("main", applicationMain)
	app.SetAttr("package", ":"+MetadataName)
	p.add(app, wrapRefs(p.appImports(library, imports())))

	switch {
	case !p.isFile(webPage) || nestedPackage(p.args, webPage) != "":
		p.dropWeb(web, name)
	case !slices.ContainsFunc(p.rules(webAppKind, webBundleKind), written) && !p.taken(webAppKind, web):
		bundle := rule.NewRule(webAppKind, web)
		bundle.SetAttr("app", ":"+name)
		p.add(bundle, nil)
	}
	for _, platform := range platformFolders {
		folder := path.Join(p.args.Rel, platform.folder)
		if common.Exists(p.args.Config, folder) && !common.Excluded(p.args.Config, folder) && !common.HasBuildFile(p.args.Config, folder) && len(p.rules(platform.kind)) == 0 {
			common.NoticeSkippedFile(folder, "is in no target: dx does not know the id of the app; add a "+platform.kind+" that names :"+name)
		}
	}
}

func (p *flutterPackage) dropWeb(web, app string) {
	if existing := common.ExistingRule(p.args.File, webAppKind, web); existing != nil && existing.AttrString("app") == ":"+app {
		p.drop(webAppKind, web)
	}
}

func isLabel(value string) bool {
	return strings.HasPrefix(value, ":") || strings.HasPrefix(value, "//") || strings.HasPrefix(value, "@")
}

func (p *flutterPackage) shippedElsewhere(attr string) (files map[string]bool, computed bool) {
	files = make(map[string]bool)
	if p.args.File == nil {
		return files, false
	}
	for _, r := range p.args.File.Rules {
		value := r.Attr(attr)
		if value == nil || r.Kind() == fontFamilyKind || r.Kind() == FlutterLibraryKind && r.Name() == p.spec.Name {
			continue
		}
		if _, literal := value.(*build.ListExpr); !literal {
			return nil, true
		}
		for _, file := range r.AttrStrings(attr) {
			files[file] = true
		}
	}
	return files, false
}

func (p *flutterPackage) bundle(library *rule.Rule) {
	values := map[string][]string{
		"assets":  p.files("asset", p.spec.Bundle.Assets),
		"shaders": p.files("shader", p.spec.Bundle.Shaders),
		"fonts":   p.fonts(),
	}
	existing := common.ExistingRule(p.args.File, FlutterLibraryKind, p.spec.Name)
	for _, attr := range bundleAttrs {
		elsewhere, computed := p.shippedElsewhere(attr)
		wanted := slices.DeleteFunc(values[attr], func(value string) bool { return elsewhere[value] })
		if computed {
			wanted = nil
		}
		if library == nil {
			if len(wanted) > 0 {
				p.notice("names " + strings.Join(wanted, ", ") + ", which no target ships; add it to the " + attr + " of a " + FlutterLibraryKind)
			}
			continue
		}
		if existing != nil {
			written := existing.Attr(attr)
			if _, literal := written.(*build.ListExpr); written != nil && !literal {
				library.SetAttr(attr, written)
				continue
			}
			undeclared := len(wanted) == 0
			for _, value := range existing.AttrStrings(attr) {
				if isLabel(value) && !p.outdatedFamily(value, wanted) || undeclared && (p.isFile(value) || p.generated[value]) {
					wanted = append(wanted, value)
				}
			}
		}
		if len(wanted) > 0 {
			slices.Sort(wanted)
			library.SetAttr(attr, slices.Compact(wanted))
		}
	}
}

var variantRE = regexp.MustCompile(`^[0-9]+(\.[0-9]+)?x$`)

func (p *flutterPackage) filesIn(folder string) (files, variants []string, err error) {
	entries, err := os.ReadDir(filepath.Join(p.args.Dir, filepath.FromSlash(folder)))
	if errors.Is(err, fs.ErrNotExist) || errors.Is(err, syscall.ENOTDIR) {
		return nil, nil, nil
	}
	if err != nil {
		return nil, nil, err
	}
	for _, e := range entries {
		file := path.Join(folder, e.Name())
		switch {
		case strings.HasPrefix(e.Name(), "."):
		case p.isFile(file):
			files = append(files, file)
		case variantRE.MatchString(e.Name()):
			variants = append(variants, file)
		}
	}
	return files, variants, nil
}

func (p *flutterPackage) files(what string, bundled []BundledFile) []string {
	var out []string
	for _, entry := range bundled {
		name := entry.Path
		if decoded, err := url.PathUnescape(name); err == nil {
			name = decoded
		}
		if entry.Limited {
			p.notice("limits the " + what + " " + name + " to some builds; dx does not write that, so add it by hand to a target that only those builds use")
			continue
		}
		file := path.Clean(name)
		folder := path.Dir(file)
		if strings.HasSuffix(name, "/") {
			folder = file
		}
		direct, variants, err := p.filesIn(folder)
		if err != nil {
			common.FailRead(p.fail, languageName, p.args.Rel, folder, err)
			continue
		}
		if folder != file {
			if !slices.Contains(direct, file) && !p.generated[file] {
				p.notice("names the " + what + " " + name + ", which is not a file of this package")
				continue
			}
			direct = []string{file}
		} else if len(direct) == 0 {
			p.notice("names the " + what + " folder " + name + ", which holds no file")
			continue
		}
		if pkg := nestedPackage(p.args, direct[0]); pkg != "" {
			p.notice("names the " + what + " " + name + ", which is in " + pkg + ", a folder with its own BUILD file; a pub package is one Bazel package, so remove that BUILD file")
			continue
		}
		out = append(out, direct...)
		for _, variant := range variants {
			for _, original := range direct {
				if scaled := path.Join(variant, path.Base(original)); p.isFile(scaled) {
					out = append(out, scaled)
				}
			}
		}
	}
	return out
}

var notInNameRE = regexp.MustCompile(`[^a-z0-9]+`)

func ruleName(text, suffix string) string {
	return strings.Trim(notInNameRE.ReplaceAllString(strings.ToLower(text), "_"), "_") + suffix
}

func (p *flutterPackage) fonts() []string {
	var families []string
	kept := make(map[string]bool)
	for _, family := range p.spec.Bundle.Families {
		name := ruleName(family.Name, fontFamilySuffix)
		for _, r := range p.rules(fontFamilyKind) {
			if cmp.Or(r.AttrString("family"), r.Name()) == family.Name {
				name = r.Name()
			}
		}
		var fonts []string
		for _, font := range family.Fonts {
			found := p.files("font", []BundledFile{{Path: font.Asset}})
			if len(found) == 0 {
				continue
			}
			if font.Weight == 0 && font.Style == "" {
				fonts = append(fonts, found[0])
				continue
			}
			styled := p.font(found[0], font, kept)
			kept[styled] = true
			fonts = append(fonts, ":"+styled)
		}
		if len(fonts) == 0 {
			continue
		}
		r := rule.NewRule(fontFamilyKind, name)
		r.SetAttr("family", family.Name)
		r.SetAttr("fonts", fonts)
		p.add(r, nil)
		kept[name] = true
		families = append(families, ":"+name)
	}
	for _, r := range p.rules(fontFamilyKind) {
		if !kept[r.Name()] && p.outdatedFamily(":"+r.Name(), families) {
			p.drop(fontFamilyKind, r.Name())
		}
	}
	for _, r := range p.rules(fontKind) {
		if src := r.AttrString("src"); !kept[r.Name()] && strings.HasSuffix(r.Name(), fontSuffix) && !isLabel(src) && !p.isFile(src) {
			p.drop(fontKind, r.Name())
		}
	}
	return families
}

func (p *flutterPackage) font(file string, font Font, used map[string]bool) string {
	name := ruleName(strings.TrimSuffix(path.Base(file), path.Ext(file)), fontSuffix)
	for _, r := range p.rules(fontKind) {
		if r.AttrString("src") == file && !used[r.Name()] {
			name = r.Name()
			break
		}
	}
	if used[name] {
		name = ruleName(fmt.Sprintf("%s_%d_%s", file, font.Weight, font.Style), fontSuffix)
	}
	r := rule.NewRule(fontKind, name)
	r.SetAttr("src", file)
	if font.Weight != 0 {
		r.SetAttr("weight", font.Weight)
	}
	if font.Style != "" {
		r.SetAttr("style", font.Style)
	}
	p.add(r, nil)
	return name
}

func (p *flutterPackage) outdatedFamily(label string, wanted []string) bool {
	family := common.ExistingRule(p.args.File, fontFamilyKind, strings.TrimPrefix(label, ":"))
	return family != nil && !slices.Contains(wanted, label) && !slices.ContainsFunc(family.AttrStrings("fonts"), func(font string) bool {
		if named := common.ExistingRule(p.args.File, fontKind, strings.TrimPrefix(font, ":")); named != nil {
			font = named.AttrString("src")
		}
		return isLabel(font) || p.isFile(font)
	})
}

func iconRefs(spec *Pubspec) []common.ImportRef {
	var refs []common.ImportRef
	if spec.Bundle.Material {
		refs = append(refs, common.ImportRef{Spec: materialIcons, Root: materialIcons})
	}
	if spec.Deps[cupertinoIcons] {
		refs = append(refs, common.ImportRef{Spec: packageScheme + cupertinoIcons + "/", Root: cupertinoIcons})
	}
	return refs
}
