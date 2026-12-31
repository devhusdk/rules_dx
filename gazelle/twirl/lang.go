package twirl

import (
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/resolve"
	"github.com/bazelbuild/buildtools/build"
	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/scala"
)

const (
	languageName = "twirl"
	libraryKind  = "twirl_library"
	ecosystem    = "maven"
	packageAttr  = "template_package"
	importsAttr  = "imports"
	twirlAPI     = "play.twirl.api"
	nodeSeq      = "scala.xml.NodeSeq"
)

var playImports = []string{
	"models._",
	"controllers._",
	"play.api.i18n._",
	"views.%format%._",
	"play.api.templates.PlayMagic._",
}

var playScalaImports = slices.Concat(playImports, []string{"play.api.mvc._", "play.api.data._"})

var playJavaImports = slices.Concat(playImports, []string{
	"java.lang._",
	"java.util._",
	"play.core.j.PlayMagicForJava._",
	"play.mvc._",
	"play.api.data.Field",
	"play.data._",
	"play.core.j.PlayFormsMagicForJava._",
})

var templateRoots = &common.ProjectFolders{Exts: common.TwirlExts, IsRoot: isTemplateRoot}

type twirlLang struct{ *common.SingleLang }

func NewLanguage() language.Language {
	return &twirlLang{common.NewClassLang(common.ClassLangSpec{
		Projects:       templateRoots,
		LanguageName:   languageName,
		LibraryKind:    libraryKind,
		DefsPackage:    "scala:defs.bzl",
		UnresolvedHint: "add a local library, a Maven artifact with dx add maven:<group>:<artifact> <version>, or a # gazelle:resolve mapping on the qualified import or its package",
		Exts:           common.TwirlExts,
		MixedPackages:  true,
		Parse:          Parse,
		IsStdLib:       scala.IsStdLib,
		Candidates:     common.JVMCandidates,
		Peers:          []string{"scala", "java", "kotlin"},
		DefaultImport:  defaultImport,
		SourceSets:     common.MavenSourceSets(nil),
		External:       ecosystem,
		LowerObjects:   true,
	})}
}

func defaultImport(name string) string {
	if name == "helper" || strings.HasPrefix(name, "helper.") {
		return "views.html." + name
	}
	return scala.DefaultImport(name)
}

func (l *twirlLang) Imports(_ *config.Config, r *rule.Rule, f *rule.File) []resolve.ImportSpec {
	if r.Kind() != libraryKind {
		return nil
	}
	seen := make(map[string]bool)
	var specs []resolve.ImportSpec
	for _, src := range common.LocalSources(f, r, "srcs") {
		if !common.IsTwirlTemplate(src) {
			continue
		}
		for _, id := range templateIDs(r.AttrString(packageAttr), src) {
			if !seen[id] {
				seen[id] = true
				specs = append(specs, resolve.ImportSpec{Lang: languageName, Imp: id})
			}
		}
	}
	return l.Indexed(r, f, specs)
}

func (l *twirlLang) GenerateRules(args language.GenerateArgs) language.GenerateResult {
	result := l.SingleLang.GenerateRules(args)
	defer common.UnmapMacros(args.Config, args.File, l.Kinds())()
	for i, r := range result.Gen {
		set, ok := result.Imports[i].(common.ImportSet)
		if r.Kind() != libraryKind || !ok {
			continue
		}
		written := r
		if existing := common.ExistingRule(args.File, libraryKind, r.Name()); existing != nil {
			written = existing
		} else {
			setTemplateAttrs(args, r)
		}
		formats := formatsOf(r.AttrStrings("srcs"))
		set.Names = common.UnionStrings(set.Names, []string{twirlAPI})
		optional := importNames(written.AttrStrings(importsAttr), formats)
		// Why: controllers render templates, so a dep on them is a circle, and Play's own jar has a package of that name.
		optional = slices.DeleteFunc(optional, func(name string) bool { return name == "controllers.*" })
		if onScala3(args.Config) {
			optional = append(optional, nodeSeq)
		}
		result.Imports[i] = set.WithOptional(optional...)
	}
	return result
}

func setTemplateAttrs(args language.GenerateArgs, r *rule.Rule) {
	if pkg := templatePackage(args.Config, args.Rel); pkg != "" {
		r.SetAttr(packageAttr, pkg)
	}
	if playApp(args.Config, splitFolders(args.Rel)) == 0 || !locked(args.Config, "play.api.templates") {
		return
	}
	if locked(args.Config, "play.data") {
		r.SetAttr(importsAttr, playJavaImports)
	} else {
		r.SetAttr(importsAttr, playScalaImports)
	}
}

func formatsOf(sources []string) []string {
	return slices.DeleteFunc(slices.Clone(common.TwirlFormats), func(format string) bool {
		return !slices.ContainsFunc(sources, func(src string) bool { return strings.HasSuffix(src, ".scala."+format) })
	})
}

func locked(c *config.Config, pkg string) bool {
	labels, _ := common.ExternalLabels(c, ecosystem, pkg)
	return len(labels) > 0
}

func onScala3(c *config.Config) bool {
	labels, _ := common.ExternalLabels(c, ecosystem, twirlAPI)
	return slices.ContainsFunc(labels, func(l label.Label) bool { return strings.HasSuffix(l.Name, "_3") })
}

func init() {
	common.RegisterLanguage(NewLanguage)
	common.RegisterProjectFolders(templateRoots)
	common.JudgeWrittenAttr(packageAttr, []string{libraryKind}, func(args language.GenerateArgs, _ *rule.Rule, value build.Expr) bool {
		return common.SameExpr(value, rule.ExprFromValue(templatePackage(args.Config, args.Rel)))
	})
	common.JudgeWrittenAttr(importsAttr, []string{libraryKind}, func(_ language.GenerateArgs, _ *rule.Rule, value build.Expr) bool {
		return sameImports(value, playJavaImports) || sameImports(value, playScalaImports)
	})
}

func sameImports(value build.Expr, generated []string) bool {
	var written []string
	list, ok := value.(*build.ListExpr)
	if !ok {
		return false
	}
	for _, item := range list.List {
		text, literal := item.(*build.StringExpr)
		if !literal {
			return false
		}
		written = append(written, text.Value)
	}
	return slices.Equal(slices.Sorted(slices.Values(written)), slices.Sorted(slices.Values(generated)))
}
