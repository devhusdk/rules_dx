package rust

import (
	"fmt"
	"path"
	"slices"
	"strings"

	"github.com/bazelbuild/bazel-gazelle/language"
	bzl "github.com/bazelbuild/buildtools/build"

	"github.com/devhusdk/rules_dx/gazelle/common"
)

const packageTestSuffix = "_test.rs"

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
		if common.IsFile(args.Config, path.Join(args.Rel, "mod.rs")) || args.Rel != "" && common.IsFile(args.Config, args.Rel+".rs") {
			return nil, nil
		}
	}
	taken := sourcesOfOtherRules(args, candidates, crates)
	return slices.DeleteFunc(tests, func(test TestTarget) bool { return taken[relativeTo(args.Rel, test.Root)] }), nil
}

func sourcesOfOtherRules(args language.GenerateArgs, candidates map[string]bool, crates CrateRoots) map[string]bool {
	taken := make(map[string]bool)
	if args.File == nil {
		return taken
	}
	regenerated := make(map[string]bool)
	for _, root := range append([]string{crates.LibRoot, crates.BinRoot}, crates.TestRoots...) {
		if root != "" {
			regenerated[relativeTo(args.Rel, root)] = true
		}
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
	owned := make(map[string]bool)
	for _, r := range args.File.Rules {
		if _, rust := rustKinds[r.Kind()]; !rust {
			for _, arg := range r.Args() {
				takeNamed(arg)
			}
			for _, attr := range r.AttrKeys() {
				takeNamed(r.Attr(attr))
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
		for _, src := range common.ExprSources(args.File, r.Attr("srcs")) {
			take(src)
		}
	}
	if args.File.File != nil {
		for _, stmt := range args.File.File.Stmt {
			if _, call := stmt.(*bzl.CallExpr); !call {
				takeNamed(stmt)
			}
		}
	}
	for root := range owned {
		delete(taken, root)
	}
	return taken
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

func loadPackageTests(sources *crateSources, exists func(string) bool, tests []TestTarget, trees map[string]map[string]*FileFacts) ([]TestTarget, error) {
	modules := make(map[string]bool)
	for _, tree := range trees {
		for file := range tree {
			modules[file] = true
		}
	}
	failed := make(map[string]error)
	for _, test := range tests {
		tree, err := sources.load(test.Root, exists)
		if err != nil {
			failed[test.Root] = err
			continue
		}
		trees[test.Root] = tree
		for file := range tree {
			if file != test.Root {
				modules[file] = true
			}
		}
	}
	var roots []TestTarget
	for _, test := range tests {
		if modules[test.Root] {
			continue
		}
		if err := failed[test.Root]; err != nil {
			return nil, err
		}
		roots = append(roots, test)
	}
	return roots, nil
}
