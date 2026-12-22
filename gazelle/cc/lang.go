package cc

import (
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
)

const languageName = "cc"

func libraryKindInfo() rule.KindInfo {
	return rule.KindInfo{
		MatchAttrs:    []string{"srcs", "hdrs"},
		NonEmptyAttrs: map[string]bool{"srcs": true, "hdrs": true},
		MergeableAttrs: map[string]bool{
			"srcs": true,
			"hdrs": true,
			"deps": true,
		},
		ResolveAttrs: map[string]bool{"deps": true},
	}
}

var ccKinds = map[string]rule.KindInfo{
	LibraryKind:   libraryKindInfo(),
	QtLibraryKind: libraryKindInfo(),
	TestKind:      common.LibraryKindInfo(),
	QtTestKind:    common.LibraryKindInfo(),
	CudaKind: rule.KindInfo{
		NonEmptyAttrs: map[string]bool{"srcs": true, "hdrs": true},
		MergeableAttrs: map[string]bool{
			"srcs": true,
			"hdrs": true,
			"deps": true,
		},
		ResolveAttrs: map[string]bool{"deps": true},
	},
}

const archsDirective = "dx_cuda_gpu_archs"

var defaultCudaArchs = []string{"sm_89"}

func configureCuda(c *config.Config, rel string, f *rule.File, rep common.Reporter) {
	if f == nil {
		return
	}
	for _, d := range f.Directives {
		if d.Key != archsDirective {
			continue
		}
		archs := strings.Fields(d.Value)
		if len(archs) == 0 {
			rep.Fail(common.InPackage(rel), "cc: %s: # gazelle:%s needs at least one arch", rel, archsDirective)
			continue
		}
		c.Exts[archsDirective] = archs
	}
}

func NewLanguage() language.Language {
	return common.NewSingleLang(common.SingleLangSpec{
		LanguageName: languageName,
		LibraryKind:  LibraryKind,
		Kinds:        ccKinds,
		DefsPackage:  "cc:defs.bzl",
		ExtraKinds:   []string{CudaKind, TestKind, QtLibraryKind, QtTestKind},
		KindDefs: map[string]string{
			CudaKind:      "@rules_dx//cuda:defs.bzl",
			QtLibraryKind: "@rules_dx//qt:defs.bzl",
			QtTestKind:    "@rules_dx//qt:defs.bzl",
		},
		IndexKinds:     []string{CudaKind, QtLibraryKind},
		Directives:     []string{archsDirective},
		ConfigureExt:   configureCuda,
		ImportAttr:     "hdrs",
		Identity:       HeaderIdentity,
		PathIdentity:   true,
		QualifiedIDs:   HeaderBasename,
		Lookups:        IncludeKeys,
		WellKnown:      wellKnownHeaders,
		IsImportSource: isCudaLibraryHeader,
		IsIndexSource:  isCudaLibraryHeader,
		IsTestSource:   IsTestSource,
		UnresolvedHint: "includes with a directory resolve by workspace or package-relative path; otherwise add a local one-header library or an exact # gazelle:resolve mapping",
		Generate:       generateRules,
	})
}

var wellKnownHeaders = map[string]string{
	"rules_cc/cc/runfiles/runfiles.h": "@rules_cc//cc/runfiles",
}

func isCudaLibraryHeader(name string) bool { return IsHeader(name) || IsCudaHeader(name) }

func generateRules(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep common.Reporter) language.GenerateResult {
	owned := make(map[string]rule.KindInfo, len(kinds))
	for k, v := range kinds {
		if k != CudaKind {
			owned[k] = v
		}
	}
	if args.Config != nil && common.IsErlangNifDir(args.Config.RepoRoot, args.Rel) {
		return language.GenerateResult{}
	}
	parsed := lexCache{}
	res := generateCc(args, owned, parsed, rep)
	cuda := generateCuda(args, parsed, rep)
	res.Gen = append(res.Gen, cuda.Gen...)
	res.Imports = append(res.Imports, cuda.Imports...)
	res.Empty = append(res.Empty, cuda.Empty...)
	return res
}

func qtLibraryAttrs(r *rule.Rule, parsed lexCache, contents map[string][]byte) error {
	modules, err := qtModules(parsed, contents)
	if err != nil {
		return err
	}
	if !slices.Equal(modules, []string{"core"}) {
		r.SetAttr("modules", modules)
	}
	var hdrs, moc []string
	for _, h := range r.AttrStrings("hdrs") {
		if parsed.get(contents[h]).definesQtMeta() {
			moc = append(moc, h)
		} else {
			hdrs = append(hdrs, h)
		}
	}
	if len(moc) > 0 {
		r.SetAttr("moc_hdrs", moc)
		if len(hdrs) > 0 {
			r.SetAttr("hdrs", hdrs)
		} else {
			r.DelAttr("hdrs")
		}
	}
	return nil
}

func (l lexed) resolvableIncludes(c *config.Config) []string {
	imports := slices.Clone(l.quoted)
	for _, inc := range l.systems {
		if common.MappedByOverride(c, languageName, inc.Path) && !slices.Contains(imports, inc.Path) {
			imports = append(imports, inc.Path)
		}
	}
	return imports
}

func generateCc(args language.GenerateArgs, kinds map[string]rule.KindInfo, parsed lexCache, rep common.Reporter) language.GenerateResult {
	return common.GenerateSingleDir(args, kinds, common.SingleDirSpec{
		LanguageName: languageName,
		LibraryKind:  LibraryKind,
		OwnsByName:   true,
		IsSource:     func(name string) bool { return IsSource(name) && !IsTestSource(name) },
		IsHeader:     func(name string) bool { return IsHeader(name) && !IsTestSource(name) },
		IsMainFile:   IsSource,
		DirName:      DirTargetName,
		DefinesMain:  func(content []byte) bool { return parsed.get(content).main },
		MainRule:     "cc_binary",
		MainPhrase:   "main-defining sources",
		ParseImports: func(content []byte) []string { return parsed.get(content).resolvableIncludes(args.Config) },
		MakeRule: func(name string, sources []string, headers []string) *rule.Rule {
			r := rule.NewRule(LibraryKind, name)
			if len(sources) > 0 {
				r.SetAttr("srcs", sources)
			}
			if len(headers) > 0 {
				r.SetAttr("hdrs", headers)
			}
			return r
		},
		Extend: func(r *rule.Rule, _ []string, contents map[string][]byte) error {
			androidAttrs(r, parsed, contents)
			if usesQt(parsed, contents) {
				r.SetKind(QtLibraryKind)
				if err := qtLibraryAttrs(r, parsed, contents); err != nil {
					return err
				}
			}
			return nil
		},
		Tests: &common.TestSpec{
			Kind:     TestKind,
			AltKinds: []string{QtTestKind},
			Make: func(name, src string, content []byte, _ common.ParsedSource) (*rule.Rule, error) {
				kind := TestKind
				one := map[string][]byte{src: content}
				if usesQt(parsed, one) {
					kind = QtTestKind
				}
				r := rule.NewRule(kind, name)
				r.SetAttr("srcs", []string{src})
				if kind == QtTestKind {
					modules, err := qtModules(parsed, one)
					if err != nil {
						return nil, err
					}
					if !slices.Equal(modules, []string{"core", "test"}) {
						r.SetAttr("modules", modules)
					}
				}
				return r, nil
			},
			IsSource: func(name string) bool { return IsSource(name) && IsTestSource(name) },
			Name:     func(src string) (string, error) { return common.SnakeName(src, SupportedSrcExts) },
		},
		Wrap: common.WrapImportSet,
	}, rep)
}

func init() { common.RegisterLanguage(NewLanguage) }
