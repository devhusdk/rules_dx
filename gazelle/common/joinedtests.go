package common

import (
	"path"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
)

const joinedTestSuffix = "_test"

func (p *ProjectFolders) testProject(c *config.Config, root string) (string, bool) {
	if p.sets.TestProject == nil {
		return "", false
	}
	project := p.sets.TestProject(c, root)
	return project, slices.ContainsFunc(p.joinedTests(c, project), func(joined string) bool { return path.Join(project, joined) == root })
}

func (p *ProjectFolders) joinedTests(c *config.Config, project string) []string {
	if p == nil || p.sets == nil || p.sets.TestRoots == nil {
		return nil
	}
	return Cached(c, "joinedtests"+p.Exts[0], project, func() []string {
		roots := p.joinable(c, project, p.sets.TestRoots(c, project))
		files := p.setSources(c, project, roots).files
		if p.listsJoinedTest(c, project, files) || len(roots) > 1 && p.closesRoots(c, project, roots, p.circles.sharedTests(absPath(c, project), files, p.Exts, func(file string) bool { return testsByContent(c, path.Join(project, file)) })) {
			return roots
		}
		return nil
	})
}

func (p *ProjectFolders) listsJoinedTest(c *config.Config, project string, files []string) bool {
	file := BuildFile(c, project)
	if file == nil {
		return false
	}
	library, err := ProjectLibraryName(language.GenerateArgs{Config: c, Rel: project, File: file})
	kind := mappedKind(c.KindMap, p.circles.language+"_test")
	return err == nil && slices.ContainsFunc(file.Rules, func(r *rule.Rule) bool {
		return r.Kind() == kind && r.Name() == library+joinedTestSuffix && listsAny(file, r, files)
	})
}

func ListsTestsUnder(c *config.Config, project, dir string) bool {
	file := BuildFile(c, project)
	return file != nil && slices.ContainsFunc(file.Rules, func(r *rule.Rule) bool {
		return strings.HasSuffix(r.Name(), joinedTestSuffix) && slices.ContainsFunc(LocalSources(file, r, "srcs"), func(src string) bool { return strings.HasPrefix(src, dir+"/") })
	})
}

func listsAny(file *rule.File, r *rule.Rule, files []string) bool {
	return slices.ContainsFunc(LocalSources(file, r, "srcs"), func(src string) bool { return slices.Contains(files, src) })
}

func (s ClassLangSpec) generateJoinedTest(args language.GenerateArgs, kinds map[string]rule.KindInfo, tests *TestSpec, roots []string, parse func(content []byte) ParsedSource, rep Reporter) language.GenerateResult {
	sources := s.Projects.setSources(args.Config, args.Rel, roots)
	if sources.err != nil {
		FailRead(rep.Fail, s.LanguageName, args.Rel, unreadFile(sources.err), sources.err)
		return language.GenerateResult{}
	}
	args.RegularFiles = slices.DeleteFunc(Placeable(args, kinds, sources.files), func(name string) bool {
		return leftOutByCompiler(args.Config, path.Join(args.Rel, name))
	})
	isSource := func(name string) bool { return HasExt(name, s.Exts) }
	dir := SingleDirSpec{
		MixedPackages: true,
		LanguageName:  s.LanguageName,
		LibraryKind:   s.LibraryKind,
		DirName:       DirTargetName,
		NameSuffix:    joinedTestSuffix,
		Parse:         parse,
		IsStdLib: func(name string) bool {
			return s.IsStdLib(name) || tests.IsImplicit != nil && tests.IsImplicit(name)
		},
		Candidates: s.Candidates,
		Wrap:       WrapImportSet,
	}.asProjectTest(tests, isSource)
	dir.Stale = nil
	result := GenerateSingleDir(args, kinds, dir, rep)
	for i, r := range result.Gen {
		srcs := r.AttrStrings("srcs")
		if set, ok := result.Imports[i].(ImportSet); ok {
			result.Imports[i] = s.Projects.circles.withoutOwn(set, absPath(args.Config, args.Rel), srcs, s.Exts)
		}
		s.setCommonSources(args, r)
		if s.OptIns != nil {
			addOptIns(args, r, s.OptIns(args.Config, args.Rel, true))
		}
		setJVMRunner(args, r, sbtRunner(args.Config, readParsed(args, srcs, parse), s.SbtFrameworks))
		if s.Resources {
			sets := make(map[string]bool)
			for _, root := range roots {
				if set := path.Dir(root); !sets[set] {
					sets[set] = true
					setResources(args, r, path.Join(args.Rel, root))
				}
			}
		}
	}
	return result
}

func (s *sourceCircles) withoutOwn(set ImportSet, dir string, files, exts []string) ImportSet {
	packages, members := make(map[string]bool), make(map[string]bool)
	for _, file := range files {
		src, ok := s.load(dir, file, exts, true)
		if !ok || len(src.provides) == 0 {
			continue
		}
		packages[src.provides[0]] = true
		for _, name := range src.provides[1:] {
			members[name] = true
		}
	}
	matches := func(name string, own map[string]bool) bool {
		return len(s.imported(name, set.Origins[name], func(candidate string) bool { return own[candidate] })) > 0
	}
	set.Names = slices.DeleteFunc(slices.Clone(set.Names), func(name string) bool { return matches(name, members) })
	var shared []string
	for _, name := range set.Names {
		if matches(name, packages) {
			shared = append(shared, name)
		}
	}
	return set.WithOptional(shared...)
}

func splitJoinedTest(args language.GenerateArgs, roots []string) (main, tests language.GenerateArgs) {
	if args.File == nil {
		return args, args
	}
	inTests := func(r *rule.Rule) bool {
		return slices.ContainsFunc(LocalSources(args.File, r, "srcs"), func(src string) bool {
			return slices.ContainsFunc(roots, func(root string) bool { return strings.HasPrefix(src, root+"/") })
		})
	}
	return WithoutRules(args, inTests), WithoutRules(args, func(r *rule.Rule) bool { return !inTests(r) })
}
