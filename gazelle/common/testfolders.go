package common

import (
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/bazelbuild/bazel-gazelle/language"
)

var testFolderNames = []string{"tests", "test"}

var testProjectSuffixes = []string{".Tests", ".Test"}

func InTestFolder(dir string) bool {
	return slices.ContainsFunc(strings.Split(dir, "/"), func(name string) bool { return slices.Contains(testFolderNames, name) })
}

func inDotnetTestFolder(dir string) bool {
	return InTestFolder(dir) || slices.ContainsFunc(strings.Split(dir, "/"), isTestProjectName)
}

func isTestProjectName(name string) bool {
	return slices.ContainsFunc(testProjectSuffixes, func(suffix string) bool { return strings.HasSuffix(name, suffix) })
}

func TestFolderMove(file, target string) string {
	return "mkdir -p " + path.Dir(target) + " && git mv " + file + " " + target
}

func WrittenSources(args language.GenerateArgs, kind string) []string {
	if args.File == nil {
		return nil
	}
	var out []string
	for _, r := range args.File.Rules {
		if r.Kind() == kind {
			out = append(out, LocalSources(args.File, r, "srcs")...)
		}
	}
	return out
}

func TestFiles(args language.GenerateArgs, kind string, files []string, isTest func(name string) bool) []string {
	var tests []string
	for _, name := range files {
		if isTest(name) {
			tests = append(tests, name)
		}
	}
	if args.File != nil {
		for _, r := range args.File.Rules {
			if r.Kind() != kind {
				continue
			}
			for _, name := range LocalSources(args.File, r, "srcs") {
				if isTest(name) && IsFile(args.Config, path.Join(args.Rel, name)) {
					tests = append(tests, name)
				}
			}
		}
	}
	slices.Sort(tests)
	return slices.Compact(tests)
}

func FailMisplacedTest(rep Reporter, language, rel, file, folder, moved string, also ...string) {
	move := strings.Join(append([]string{TestFolderMove(file, moved)}, also...), " && ")
	rep.Fail(InPackage(rel), "%s: %s: %s is a test, and it belongs under %s: %s", language, rel, file, folder, move)
}

func (s ClassLangSpec) requireTestFolders(args language.GenerateArgs, kind string, generated []string, parse func([]byte) ParsedSource, rep Reporter) {
	project := ""
	if s.Projects != nil && s.Projects.IsRoot(args.Config, args.Rel) {
		project = s.Projects.fileStem(args.RegularFiles)
	}
	sources := slices.Concat(generated, WrittenSources(args, kind))
	slices.Sort(sources)
	for _, src := range slices.Compact(sources) {
		if !HasExt(src, s.Exts) {
			continue
		}
		content, err := ReadOptional(filepath.Join(args.Dir, filepath.FromSlash(src)))
		if err != nil {
			FailRead(rep.Fail, s.LanguageName, args.Rel, src, err)
		}
		if content == nil {
			continue
		}
		if parsed := parse(content); !parsed.hasTests() && !s.TestNames.isTest(path.Base(src), s.Exts, parsed) {
			continue
		}
		file := path.Join(args.Rel, src)
		switch {
		case project == "" && !inDotnetTestFolder(path.Dir(file)):
			rep.Fail(InPackage(args.Rel), "%s: %s holds tests, and test files are in a tests or test folder or a *%s project: %s",
				s.LanguageName, file, testProjectSuffixes[0], TestFolderMove(file, path.Join(path.Dir(file), testFolderNames[0], path.Base(file))))
		case project != "" && !inDotnetTestFolder(args.Rel):
			sibling := args.Rel
			if sibling == "" {
				sibling = project
			}
			rep.Fail(InPackage(args.Rel), "%s: %s holds tests, and a tests folder inside a project is compiled into it, so tests are in a sibling test project: %s",
				s.LanguageName, file, TestFolderMove(file, path.Join(sibling+testProjectSuffixes[0], src)))
		}
	}
}
