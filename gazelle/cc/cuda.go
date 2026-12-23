package cc

import (
	"slices"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/buildtools/build"
)

const cudaSuffix = "_cuda"

var cudaKinds = map[string]rule.KindInfo{
	CudaKind:       ccKinds[CudaKind],
	CudaBinaryKind: ccKinds[CudaBinaryKind],
}

func generateCuda(args language.GenerateArgs, parsed lexCache, rep common.Reporter) language.GenerateResult {
	var archs []string
	if args.Config != nil {
		archs = common.As[[]string](args.Config.Exts[archsDirective])
	}
	if len(archs) == 0 {
		archs = defaultCudaArchs
	}
	res := common.GenerateSingleDir(args, cudaKinds, common.SingleDirSpec{
		LanguageName: languageName,
		LibraryKind:  CudaKind,
		OwnsByName:   true,
		IsSource:     func(name string) bool { return IsCudaSource(name) && !IsTestSource(name) },
		IsHeader:     func(name string) bool { return IsCudaHeader(name) && !IsTestSource(name) },
		IsMainFile:   IsCudaSource,
		DirName:      DirTargetName,
		NameSuffix:   cudaSuffix,
		DefinesMain:  func(content []byte) bool { return parsed.get(content).main },
		ParseImports: func(content []byte) []string { return parsed.get(content).resolvableIncludes(args.Config) },
		MainRule:     CudaBinaryKind,
		MakeRule: func(name string, sources []string, headers []string) *rule.Rule {
			r := libraryRule(CudaKind, name, sources, headers)
			r.SetAttr("gpu_archs", archs)
			return r
		},
		Binaries: &common.BinarySpec{
			Clashes:   func(name, libName string) bool { return name+cudaSuffix == libName },
			Generated: func(attr string, _ build.Expr) bool { return attr == "gpu_archs" },
			Make: func(r *rule.Rule, _ common.ExistingBinary, _ string, _ []byte, _ common.ParsedSource) error {
				r.SetAttr("gpu_archs", archs)
				return nil
			},
		},
		Wrap: common.WrapImportSet,
	}, rep)
	if args.File == nil {
		return res
	}
	for _, lib := range res.Gen {
		if lib.Kind() != CudaKind {
			continue
		}
		at := slices.IndexFunc(args.File.Rules, func(r *rule.Rule) bool {
			return (r.Kind() == CudaBinaryKind || r.Kind() == "cuda_test") && r.Name()+cudaSuffix == lib.Name()
		})
		if at >= 0 {
			r := args.File.Rules[at]
			rep.Fail(common.InPackage(args.Rel), "cc: %s: %s(%s) already creates %s; rename it or the generated target", args.Rel, r.Kind(), r.Name(), lib.Name())
			return language.GenerateResult{}
		}
	}
	return res
}
