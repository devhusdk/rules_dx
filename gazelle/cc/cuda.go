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
	CudaBenchKind:  ccKinds[CudaBenchKind],
}

func generateCuda(args language.GenerateArgs, parsed lexCache, rep common.Reporter) language.GenerateResult {
	archs := common.CudaArchs(args.Config)
	res := common.GenerateSingleDir(args, cudaKinds, common.SingleDirSpec{
		LanguageName: languageName,
		LibraryKind:  CudaKind,
		IsSource:     func(name string) bool { return IsCudaSource(name) && !IsTestSource(name) },
		IsHeader:     func(name string) bool { return IsCudaHeader(name) && !IsTestSource(name) },
		IsMainFile:   IsCudaSource,
		DirName:      DirTargetName,
		NameSuffix:   cudaSuffix,
		DefinesMain: func(content []byte) bool {
			l := parsed.get(content)
			return l.main || l.nvbenchmarks()
		},
		ParseImports: func(content []byte) []string { return parsed.get(content).resolvableIncludes(args.Config) },
		Mentions:     func(content []byte) []string { return parsed.get(content).systemPaths() },
		MainRule:     CudaBinaryKind,
		MakeRule: func(name string, sources []string, headers []string) *rule.Rule {
			r := libraryRule(CudaKind, name, sources, headers)
			r.SetAttr("gpu_archs", archs)
			return r
		},
		Binaries: &common.BinarySpec{
			AltKinds:  []string{CudaBenchKind},
			Clashes:   func(name, libName string) bool { return name+cudaSuffix == libName },
			Generated: func(attr string, _ build.Expr) bool { return attr == "gpu_archs" },
			Make: func(r *rule.Rule, existing common.ExistingBinary, _ string, content []byte, _ common.ParsedSource) error {
				if existing.Rule == nil && parsed.get(content).nvbenchmarks() {
					r.SetKind(CudaBenchKind)
				}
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
			return (r.Kind() == CudaBinaryKind || r.Kind() == CudaBenchKind || r.Kind() == "cuda_test") && r.Name()+cudaSuffix == lib.Name()
		})
		if at >= 0 {
			r := args.File.Rules[at]
			rep.Fail(common.InPackage(args.Rel), "cc: %s: %s(%s) already creates %s; rename it or the generated target", args.Rel, r.Kind(), r.Name(), lib.Name())
			return language.GenerateResult{}
		}
	}
	return res
}
