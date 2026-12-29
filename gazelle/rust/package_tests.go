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

	"github.com/devhusdk/rules_dx/gazelle/common"
)

const packageTestSuffix = "_test.rs"

func discoverPackageTests(args language.GenerateArgs, files []string) ([]TestTarget, error) {
	var tests []TestTarget
	var names []string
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
		names = append(names, name)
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
	refs := fileRefsIn(args.Config, enclosingPackage(args))
	if args.File == nil && usedFromOutside(refs.modules, args.Rel) {
		return nil, nil
	}
	placeable := common.Placeable(args, rustKinds, names)
	return slices.DeleteFunc(tests, func(test TestTarget) bool {
		name := relativeTo(args.Rel, test.Root)
		return !slices.Contains(placeable, name) || ownedInLoop(args, testKind, name) || len(refs.modules[test.Root]) > 0 ||
			len(refs.includes[test.Root]) > 0 && partOfOtherTest(args, name) || rootsTestLibrary(args, name)
	}), nil
}

func rootsTestLibrary(args language.GenerateArgs, name string) bool {
	if args.File == nil {
		return false
	}
	shared := false
	for _, r := range args.File.Rules {
		if !hasCrateRoot(args.Rel, r, name) {
			continue
		}
		if r.Kind() == testKind {
			return false
		}
		shared = shared || r.Kind() == libraryKind && r.AttrBool("testonly")
	}
	return shared
}

func partOfOtherTest(args language.GenerateArgs, name string) bool {
	if args.File == nil {
		return false
	}
	part := false
	for _, r := range args.File.Rules {
		if r.Kind() != testKind {
			continue
		}
		if hasCrateRoot(args.Rel, r, name) || r.Name()+".rs" == name && mayRootCrate(args.File, r, name) {
			return false
		}
		part = part || slices.ContainsFunc([]string{"srcs", compileDataAttr}, func(attr string) bool {
			return slices.Contains(common.LocalSources(args.File, r, attr), name)
		})
	}
	return part
}

func (l *rustLang) requireTestsDir(args language.GenerateArgs, root string) {
	if underTestsDir(root) || rootsProgramOrLibrary(args, relativeTo(args.Rel, root)) {
		return
	}
	moved := path.Join(path.Dir(root), "tests", path.Base(root))
	message := fmt.Sprintf("rust: %s: %s is an integration test, and integration tests live in a tests directory: %s", args.Rel, root, common.TestFolderMove(root, common.FreeTarget(args.Config, root, moved)))
	if !slices.ContainsFunc(l.errors, func(e common.GenerationError) bool { return e.Message == message }) {
		l.fail(common.InPackage(args.Rel), "%s", message)
	}
}

func (l *rustLang) requireWrittenTestsDirs(args language.GenerateArgs) {
	if args.File == nil {
		return
	}
	for _, r := range args.File.Rules {
		if r.Kind() != testKind || r.Attr("crate") != nil {
			continue
		}
		name, ok := common.LocalSource(args.Rel, effectiveCrateRoot(r))
		if ok && strings.HasSuffix(name, packageTestSuffix) {
			l.requireTestsDir(args, path.Join(args.Rel, name))
		}
	}
}

func rootsProgramOrLibrary(args language.GenerateArgs, name string) bool {
	return args.File != nil && slices.ContainsFunc(args.File.Rules, func(r *rule.Rule) bool {
		return r.Kind() != testKind && (hasCrateRoot(args.Rel, r, name) || r.Name()+".rs" == name && mayRootCrate(args.File, r, name))
	})
}

func underTestsDir(root string) bool {
	return slices.Contains(strings.Split(path.Dir(root), "/"), "tests")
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
				if name, found := ref.file(file, pkg); found && common.IsFile(c, name) {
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
