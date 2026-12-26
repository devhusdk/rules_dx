package common

import (
	"sync"

	"github.com/bazelbuild/buildtools/build"
)

var (
	moduleDeps  sync.Map
	moduleRepos sync.Map
)

func ModuleDeps(repoRoot string) map[string]bool {
	if deps, ok := moduleDeps.Load(repoRoot); ok {
		return MustAs[map[string]bool](deps)
	}
	deps, _ := moduleDeps.LoadOrStore(repoRoot, readModuleDeps(repoRoot))
	return MustAs[map[string]bool](deps)
}

func readModuleDeps(repoRoot string) map[string]bool {
	deps := map[string]bool{}
	for _, call := range moduleCalls(repoRoot) {
		if fn, ok := call.X.(*build.Ident); !ok || fn.Name != "bazel_dep" || hasStarStar(call) {
			continue
		}
		if name, ok := stringArg(call, "name"); ok {
			deps[name] = true
		}
	}
	return deps
}

func ModuleRepos(repoRoot string) map[string]bool {
	if repos, ok := moduleRepos.Load(repoRoot); ok {
		return MustAs[map[string]bool](repos)
	}
	repos, _ := moduleRepos.LoadOrStore(repoRoot, readModuleRepos(repoRoot))
	return MustAs[map[string]bool](repos)
}

func readModuleRepos(repoRoot string) map[string]bool {
	repos := map[string]bool{}
	for _, call := range moduleCalls(repoRoot) {
		if fn, ok := call.X.(*build.Ident); !ok || fn.Name != "use_repo" || len(call.List) == 0 {
			continue
		}
		for _, arg := range call.List[1:] {
			if assign, ok := arg.(*build.AssignExpr); ok {
				if lhs, lhsOK := assign.LHS.(*build.Ident); lhsOK {
					repos[lhs.Name] = true
				}
				continue
			}
			if unpacked, ok := arg.(*build.UnaryExpr); ok && unpacked.Op == "**" {
				if dict, dictOK := unpacked.X.(*build.DictExpr); dictOK {
					for _, entry := range dict.List {
						if name, nameOK := stringValue(entry.Key); nameOK {
							repos[name] = true
						}
					}
				}
				continue
			}
			if name, ok := stringValue(arg); ok {
				repos[name] = true
			}
		}
	}
	return repos
}
