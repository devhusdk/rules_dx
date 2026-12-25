package rust

import (
	"fmt"
	"os"
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	bzl "github.com/bazelbuild/buildtools/build"

	"github.com/devhusdk/rules_dx/gazelle/common"
)

const (
	packageTestSuffix = "_test.rs"
	testSuiteKind     = "rust_test_suite"
)

func discoverPackageTests(args language.GenerateArgs, files []string, crates CrateRoots) ([]TestTarget, error) {
	var tests []TestTarget
	candidates := make(map[string]bool)
	for _, file := range files {
		name := relativeTo(args.Rel, file)
		if !strings.HasSuffix(name, packageTestSuffix) || strings.Contains(name, "/") {
			continue
		}
		stem, err := common.Normalize(strings.TrimSuffix(name, ".rs"))
		if err != nil {
			return nil, fmt.Errorf("rust: test root %s: %w", file, err)
		}
		tests = append(tests, TestTarget{Name: IntegrationTestName(stem), Root: file})
		candidates[name] = true
	}
	if len(tests) == 0 {
		return nil, nil
	}
	if args.File == nil {
		if owner, ok := common.AncestorOwner(args.Config, args.Rel); ok {
			common.NoticeAncestorOwned(args.Rel, owner)
			return nil, nil
		}
		if path.Base(args.Rel) == "tests" {
			noticeIgnoredParent(args, tests)
			return nil, nil
		}
	}
	declared := fileRefsIn(args.Config, enclosingPackage(args)).modules
	if args.File == nil && usedFromOutside(declared, args.Rel) {
		return nil, nil
	}
	taken := sourcesOfOtherRules(args, candidates, crates)
	return slices.DeleteFunc(tests, func(test TestTarget) bool {
		return taken[relativeTo(args.Rel, test.Root)] || len(declared[test.Root]) > 0
	}), nil
}

func noticeIgnoredParent(args language.GenerateArgs, tests []TestTarget) {
	dir := strings.TrimSuffix(path.Dir(args.Rel), ".")
	file := common.BuildFile(args.Config, dir)
	if file == nil || !slices.ContainsFunc(file.Directives, func(d rule.Directive) bool { return d.Key == "ignore" }) {
		return
	}
	var names []string
	for _, test := range tests {
		names = append(names, relativeTo(args.Rel, test.Root))
	}
	where := dir
	if where == "" {
		where = "the repository root"
	}
	fmt.Fprintf(os.Stderr, "rust: %s: %s get no rust_test, because %s has \"# gazelle:ignore\"; add a BUILD file to %s or write the rules in %s\n",
		args.Rel, strings.Join(names, ", "), path.Join(dir, filepath.Base(file.Path)), args.Rel, where)
}

func enclosingPackage(args language.GenerateArgs) string {
	if args.File != nil {
		return args.Rel
	}
	top := args.Rel
	for dir := range common.Parents(args.Rel) {
		top = dir
		if common.HasBuildFile(args.Config, dir) {
			break
		}
	}
	return top
}

func usedFromOutside(users map[string][]string, dir string) bool {
	inside := func(file string) bool { return strings.HasPrefix(file, dir+"/") }
	for used, by := range users {
		if inside(used) && slices.ContainsFunc(by, func(file string) bool { return !inside(file) }) {
			return true
		}
	}
	return false
}

type fileRefs struct {
	modules  map[string][]string
	includes map[string][]string
}

func fileRefsIn(c *config.Config, pkg string) fileRefs {
	return common.Cached(c, "rust-file-refs", pkg, func() fileRefs {
		files, err := sourceFiles(c, pkg, func(func(string) bool) bool { return false })
		if err != nil {
			return fileRefs{}
		}
		known := setOf(files)
		sources := newCrateSources(func(name string) ([]byte, error) {
			return os.ReadFile(filepath.Join(c.RepoRoot, filepath.FromSlash(name)))
		})
		refs := fileRefs{modules: make(map[string][]string), includes: make(map[string][]string)}
		for _, file := range files {
			facts, factsErr := sources.facts(file, file)
			if factsErr != nil {
				continue
			}
			for _, ref := range facts.Includes {
				if name := path.Join(path.Dir(file), ref.Path); !path.IsAbs(ref.Path) && common.IsFile(c, name) {
					refs.includes[name] = append(refs.includes[name], file)
				}
			}
			for _, m := range facts.Modules {
				if m.Inline {
					continue
				}
				for _, dir := range moduleDirs(file) {
					found := slices.DeleteFunc(m.candidates(file, dir), func(name string) bool { return !known[name] || name == file })
					for _, name := range found {
						refs.modules[name] = append(refs.modules[name], file)
					}
					if len(found) > 0 {
						break
					}
				}
			}
		}
		return refs
	})
}

func moduleDirs(file string) []string {
	switch path.Base(file) {
	case "lib.rs", "main.rs", "mod.rs":
		return []string{path.Dir(file)}
	}
	return []string{strings.TrimSuffix(file, ".rs"), path.Dir(file)}
}

func sourcesOfOtherRules(args language.GenerateArgs, candidates map[string]bool, crates CrateRoots) map[string]bool {
	taken := make(map[string]bool)
	if args.File == nil {
		return taken
	}
	regenerated := make(map[string]bool)
	for _, root := range crates.all() {
		regenerated[relativeTo(args.Rel, root)] = true
	}
	take := func(src string) {
		if name, local := common.LocalSource(args.Rel, src); local {
			taken[name] = true
		}
	}
	takeNamed := func(e bzl.Expr) {
		for _, src := range namedStrings(e) {
			take(src)
		}
	}
	takeGlobbed := func(e bzl.Expr) {
		_, computed := common.ReadItems(args.File, e)
		for _, part := range computed {
			for _, src := range common.ExprSources(args.File, part) {
				take(src)
			}
		}
	}
	owned := make(map[string]bool)
	for _, r := range args.File.Rules {
		if _, rust := rustKinds[r.Kind()]; !rust {
			for _, arg := range r.Args() {
				takeNamed(arg)
			}
			for _, attr := range r.AttrKeys() {
				takeNamed(r.Attr(attr))
			}
			if isTestKind(r.Kind()) {
				takeGlobbed(r.Attr("srcs"))
			}
			continue
		}
		if r.Kind() == corpusKind {
			continue
		}
		root, _ := common.LocalSource(args.Rel, effectiveCrateRoot(r))
		if regenerated[root] {
			continue
		}
		if r.Kind() == testKind {
			if root == "" && mayRootCrate(args.File, r, r.Name()+".rs") {
				root = r.Name() + ".rs"
			}
			if candidates[root] {
				owned[root] = true
				continue
			}
		}
		takeNamed(r.Attr("srcs"))
	}
	if args.File.File != nil {
		for _, stmt := range args.File.File.Stmt {
			if _, call := stmt.(*bzl.CallExpr); call {
				continue
			}
			takeNamed(stmt)
			if loop, ok := stmt.(*bzl.Comprehension); ok && callsTestKind(loop.Body) {
				for _, clause := range loop.Clauses {
					if each, eachOK := clause.(*bzl.ForClause); eachOK {
						takeGlobbed(each.X)
					}
				}
			}
		}
	}
	for root := range owned {
		delete(taken, root)
	}
	return taken
}

func isTestKind(kind string) bool {
	return kind == testKind || kind == testSuiteKind
}

func callsTestKind(e bzl.Expr) bool {
	found := false
	bzl.Walk(e, func(x bzl.Expr, _ []bzl.Expr) {
		if call, ok := x.(*bzl.CallExpr); ok {
			name, named := call.X.(*bzl.Ident)
			found = found || named && isTestKind(name.Name)
		}
	})
	return found
}

func namedStrings(e bzl.Expr) []string {
	var named []string
	bzl.Walk(e, func(x bzl.Expr, ancestors []bzl.Expr) {
		str, ok := x.(*bzl.StringExpr)
		if ok && !slices.ContainsFunc(ancestors, isGlob) {
			named = append(named, str.Value)
		}
	})
	return named
}

func isGlob(e bzl.Expr) bool {
	call, ok := e.(*bzl.CallExpr)
	if !ok {
		return false
	}
	name, ok := call.X.(*bzl.Ident)
	return ok && name.Name == "glob"
}
