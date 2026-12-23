package cc

import (
	"path/filepath"
	"sort"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
)

func generateCuda(args language.GenerateArgs, parsed lexCache, rep common.Reporter) language.GenerateResult {
	base, err := common.PackageTargetName(args)
	if err != nil {
		if hasCudaFiles(args.RegularFiles) {
			rep.Fail(common.InPackage(args.Rel), "cc: %s: %v", args.Rel, err)
		}
		return language.GenerateResult{}
	}
	name := base + "_cuda"

	owned := map[string]bool{}
	var existing *rule.Rule
	if args.File != nil {
		for _, r := range args.File.Rules {
			if !strings.HasPrefix(r.Kind(), "cuda_") {
				continue
			}
			if r.Name() == name {
				existing = r
				continue
			}
			for _, attr := range []string{"srcs", "hdrs"} {
				for _, f := range common.LocalSources(args.File, r, attr) {
					owned[f] = true
				}
			}
		}
	}

	var srcs, hdrs []string
	for _, f := range args.RegularFiles {
		if IsTestSource(f) || owned[f] {
			continue
		}
		switch {
		case IsCudaSource(f):
			srcs = append(srcs, f)
		case IsCudaHeader(f):
			hdrs = append(hdrs, f)
		}
	}
	sort.Strings(srcs)
	sort.Strings(hdrs)

	if len(srcs) == 0 && len(hdrs) == 0 {
		if existing != nil && existing.Kind() == CudaKind {
			return language.GenerateResult{Empty: []*rule.Rule{rule.NewRule(CudaKind, name)}}
		}
		return language.GenerateResult{}
	}

	var archs []string
	if args.Config != nil {
		archs = common.As[[]string](args.Config.Exts[archsDirective])
	}
	if len(archs) == 0 {
		archs = defaultCudaArchs
	}

	seen := map[string]bool{}
	var imports []string
	for _, f := range append(append([]string{}, srcs...), hdrs...) {
		content, readErr := common.ReadSource(filepath.Join(args.Dir, f))
		if readErr != nil {
			rep.Fail(common.InPackage(args.Rel), "cc: %s: read %s: %v", args.Rel, f, readErr)
			continue
		}
		l := parsed.get(content)
		if IsCudaSource(f) && l.main {
			rep.Fail(common.InPackage(args.Rel), "cc: %s: %s defines main; thin cuda_binary entries stay handwritten, so split main-defining sources into their own directory before adopting generation", args.Rel, f)
			continue
		}
		for _, inc := range l.resolvableIncludes(args.Config) {
			if !seen[inc] {
				seen[inc] = true
				imports = append(imports, inc)
			}
		}
	}
	if rep.Failed() {
		return language.GenerateResult{}
	}
	sort.Strings(imports)

	if args.File != nil {
		for _, r := range args.File.Rules {
			switch r.Kind() {
			case "cuda_binary", "cuda_test":
				if r.Name() == base {
					rep.Fail(common.InPackage(args.Rel), "cc: %s: %s(%s) already creates %s; rename it or the generated target", args.Rel, r.Kind(), r.Name(), name)
					return language.GenerateResult{}
				}
			}
		}
	}
	if checkErr := common.CheckClaims(args.File, args.OtherGen, []common.Claimant{{Name: name, Source: args.Rel, Kind: CudaKind}}); checkErr != nil {
		rep.Fail(common.InPackage(args.Rel), "cc: %s: %v", args.Rel, checkErr)
		return language.GenerateResult{}
	}

	r := rule.NewRule(CudaKind, name)
	if len(srcs) > 0 {
		r.SetAttr("srcs", srcs)
	}
	if len(hdrs) > 0 {
		r.SetAttr("hdrs", hdrs)
	}
	r.SetAttr("gpu_archs", archs)
	common.MarkFixtureTestonly(args, r)
	return language.GenerateResult{Gen: []*rule.Rule{r}, Imports: []any{common.WrapImportSet(imports)}}
}

func hasCudaFiles(files []string) bool {
	for _, f := range files {
		if IsCudaSource(f) || IsCudaHeader(f) {
			return true
		}
	}
	return false
}
