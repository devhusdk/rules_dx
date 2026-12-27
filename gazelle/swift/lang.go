package swift

import (
	"path"
	"regexp"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/resolve"
)

const (
	languageName = "swift"
	importKind   = "swift_import"
)

var swiftKinds = map[string]rule.KindInfo{
	LibraryKind:  common.LibraryKindInfo(),
	BinaryKind:   common.LibraryKindInfo(),
	TestKind:     common.LibraryKindInfo(),
	importKind:   {},
	IOSAppKind:   appKindInfo,
	MacOSAppKind: appKindInfo,
}

var manifestName = regexp.MustCompile(`^Package(@swift-\d+(\.\d+){0,2})?\.swift$`)

var flutterModules = []string{"Flutter", "FlutterMacOS"}

type swiftLang struct {
	*common.SingleLang
}

func NewLanguage() language.Language {
	return &swiftLang{SingleLang: common.NewSingleLang(common.SingleLangSpec{
		LanguageName:   languageName,
		LibraryKind:    LibraryKind,
		Kinds:          swiftKinds,
		ExtraKinds:     []string{BinaryKind, TestKind, IOSAppKind, MacOSAppKind, importKind},
		IndexKinds:     []string{importKind},
		DefsPackage:    "swift:defs.bzl",
		KindDefs:       map[string]string{IOSAppKind: appleDefs, MacOSAppKind: appleDefs, importKind: "@rules_swift//swift:swift_import.bzl"},
		ImportAttr:     "srcs",
		IsImportSource: isSupported,
		IsTestSource:   IsTestSource,
		IsStdLib:       IsStdLib,
		ShadowsStdLib:  true,
		ProvidedBy:     []string{"cc"},
		External:       "swiftpm",
		CompileDeps:    []string{"private_deps"},
		UnresolvedHint: "add a swift_library with that name or module_name, or an exact # gazelle:resolve swift mapping",
		Generate:       generateRules,
	})}
}

func (l *swiftLang) Imports(_ *config.Config, r *rule.Rule, f *rule.File) []resolve.ImportSpec {
	if r.Kind() != LibraryKind && r.Kind() != importKind {
		return nil
	}
	name := r.AttrString("module_name")
	if name == "" {
		name = ModuleName(r.Name())
	}
	return l.Indexed(r, f, []resolve.ImportSpec{{Lang: languageName, Imp: name}})
}

func isSupported(name string) bool { return common.HasExt(name, SupportedExts) }

func generateRules(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep common.Reporter) language.GenerateResult {
	parsed := parseCache{}
	entries, appKind := appEntries(args, parsed, rep)
	appMain := appMainFiles(args, parsed, rep)
	scripts := foreignSources(args, kinds, parsed, rep)
	res := common.GenerateSingleDir(args, kinds, common.SingleDirSpec{
		LanguageName: languageName,
		LibraryKind:  LibraryKind,
		IsSource: func(file string) bool {
			return isSupported(file) && !IsTestSource(file) && !appMain[file] && !scripts[file]
		},
		DirName:     DirTargetName,
		IsEntryFile: IsEntryFile,
		IsMainFile:  func(file string) bool { return !entries[file] },
		Parse:       parsed.get,
		MainRule:    BinaryKind,
		Binaries:    &common.BinarySpec{},
		Wrap:        common.WrapImportSet,
		Tests: &common.TestSpec{
			Kind:        TestKind,
			IsSource:    func(file string) bool { return isSupported(file) && IsTestSource(file) },
			Name:        func(src string) (string, error) { return common.SnakeName(src, SupportedExts) },
			DepsRunners: []string{iosAppTestKind},
		},
	}, rep)
	var apps []*rule.Rule
	for _, r := range res.Gen {
		if r.Kind() != LibraryKind {
			continue
		}
		if appKind != "" && ownsEntry(r, entries) {
			app := appRule(appKind, r.Name())
			common.CarryAttr(args.File, app, "entry")
			apps = append(apps, app)
		}
	}
	libraries := make(map[string]bool)
	for _, r := range slices.Concat(res.Gen, res.Empty) {
		libraries[r.Name()] = r.Kind() == LibraryKind
	}
	for _, app := range apps {
		res.Gen = append(res.Gen, app)
		res.Imports = append(res.Imports, nil)
	}
	return common.MergeStaleOwned(args, res, appKinds, func(r *rule.Rule) bool {
		library, generated := strings.CutSuffix(r.Name(), appSuffix)
		return generated && libraries[library] && common.SameAttrs(args.File, r, appRule(r.Kind(), library))
	})
}

func foreignSources(args language.GenerateArgs, kinds map[string]rule.KindInfo, parsed parseCache, rep common.Reporter) map[string]bool {
	owners := common.FileOwners(args, kinds)
	scripts, flutter, written := make(map[string]bool), false, false
	for _, file := range args.RegularFiles {
		if !isSupported(file) {
			continue
		}
		content, ok := common.ReadReported(rep.Fail, languageName, args.Dir, args.Rel, file)
		if !ok {
			continue
		}
		imports := parsed.get(content).Imports
		written = written || len(owners.Of(file)) > 0
		switch {
		case manifestName.MatchString(path.Base(file)) && slices.Contains(imports, "PackageDescription"):
			scripts[file] = true
		case slices.Contains(imports, "PackagePlugin"):
			scripts[file] = true
			if len(owners.Of(file)) == 0 {
				common.NoticeSkippedFile(path.Join(args.Rel, file), "is in no target: it is part of a SwiftPM plugin, and only SwiftPM can build those")
			}
		case slices.ContainsFunc(flutterModules, func(module string) bool {
			return slices.Contains(imports, module) && !common.MappedByOverride(args.Config, languageName, module)
		}):
			flutter = true
		}
	}
	if !flutter || written {
		return scripts
	}
	// Why: the files of one folder are one module, so a file without the import can't be built alone either.
	for _, file := range args.RegularFiles {
		if isSupported(file) && !scripts[file] {
			scripts[file] = true
			common.NoticeSkippedFile(path.Join(args.Rel, file), "is in no target: its folder imports the Flutter framework, and the Flutter tool builds those files")
		}
	}
	return scripts
}

func init() { common.RegisterLanguage(NewLanguage) }

func ownsEntry(r *rule.Rule, entries map[string]bool) bool {
	for _, src := range r.AttrStrings("srcs") {
		if entries[src] {
			return true
		}
	}
	return false
}
