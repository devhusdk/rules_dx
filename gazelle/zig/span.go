package zig

import (
	"cmp"
	"errors"
	"fmt"
	"io/fs"
	"maps"
	"os"
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
)

type folder struct {
	files   []string
	blocker string
}

type unreadable struct {
	file string
	err  error
}

type span struct {
	rooted  bool
	folders map[string]folder
	errs    []unreadable
}

func spanOf(c *config.Config, rel string) span {
	return common.Cached(c, "zig_span", rel, func() span { return loadSpan(c, rel) })
}

func loadSpan(c *config.Config, rel string) span {
	s := span{folders: make(map[string]folder)}
	dir := filepath.Join(c.RepoRoot, filepath.FromSlash(rel))
	fail := func(file string, err error) {
		if !errors.Is(err, fs.ErrNotExist) {
			s.errs = append(s.errs, unreadable{file, err})
		}
	}
	top, err := listFiles(c, rel, ".")
	if err != nil {
		fail(".", err)
	}
	args := language.GenerateArgs{Config: c, Dir: dir, Rel: rel, File: common.BuildFile(c, rel)}
	defer common.OriginalKinds(args, zigKinds)()
	rules := rulesOf(args)
	left := slices.DeleteFunc(common.Placeable(args, zigKinds, top), func(file string) bool { return !isModuleSource(file) || !rules.places(file) })
	s.rooted = slices.ContainsFunc(left, func(file string) bool { return !definesMain(filepath.Join(dir, filepath.FromSlash(file))) })
	for len(left) > 0 {
		file := left[len(left)-1]
		left = left[:len(left)-1]
		content, readErr := common.ReadSource(filepath.Join(dir, filepath.FromSlash(file)))
		if readErr != nil {
			fail(file, readErr)
			continue
		}
		for _, raw := range analyze(content).fileRefs {
			ref, inside := resolveRef(file, raw)
			in := path.Dir(ref)
			if _, known := s.folders[in]; !inside || known || in == "." || !isModuleSource(ref) || buildFileBetween(c, rel, in) {
				continue
			}
			files, listErr := listFiles(c, rel, in)
			if listErr != nil {
				fail(in, listErr)
				continue
			}
			if !slices.Contains(files, ref) {
				continue
			}
			for _, between := range foldersBelow(in) {
				if _, known := s.folders[between]; known {
					continue
				}
				if files, listErr = listFiles(c, rel, between); listErr != nil {
					fail(between, listErr)
					continue
				}
				joined := folder{files: slices.DeleteFunc(files, func(file string) bool {
					return IsTestSource(file) && !rules.places(file)
				})}
				if !slices.ContainsFunc(joined.files, isModuleSource) {
					continue
				}
				for _, member := range joined.files {
					if !isSupported(member) || IsBuildScript(member) || !rules.places(member) {
						continue
					}
					if !isModuleSource(member) || definesMain(filepath.Join(dir, filepath.FromSlash(member))) {
						joined.blocker = cmp.Or(joined.blocker, member)
					}
					left = append(left, member)
				}
				s.folders[between] = joined
			}
		}
	}
	return s
}

func definesMain(file string) bool {
	content, err := common.ReadSource(file)
	return err == nil && analyze(content).main
}

func listFiles(c *config.Config, rel, in string) ([]string, error) {
	var files []string
	err := common.WalkFollow(os.DirFS(filepath.Join(c.RepoRoot, filepath.FromSlash(rel))), in, func(name string, dir bool) error {
		if dir {
			return fs.SkipDir
		}
		if !common.Excluded(c, path.Join(rel, name)) {
			files = append(files, name)
		}
		return nil
	})
	return files, err
}

func resolveRef(file, raw string) (ref string, inside bool) {
	ref = path.Join(path.Dir(file), raw)
	return ref, !path.IsAbs(raw) && !strings.Contains(raw, "\\") && ref != ".." && !strings.HasPrefix(ref, "../")
}

func buildFileBetween(c *config.Config, rel, in string) bool {
	return slices.ContainsFunc(foldersBelow(in), func(dir string) bool { return common.HasBuildFile(c, path.Join(rel, dir)) })
}

func foldersBelow(in string) []string {
	var dirs []string
	for dir := range common.Ancestors(in) {
		if dir != "" && dir != "." {
			dirs = append(dirs, dir)
		}
	}
	return dirs
}

func inParentModule(args language.GenerateArgs, rep common.Reporter) bool {
	if args.File != nil || !slices.ContainsFunc(args.RegularFiles, isSupported) {
		return false
	}
	type ancestor struct {
		rel  string
		errs []unreadable
	}
	var failed []ancestor
	for rel := range common.Parents(args.Rel) {
		s := spanOf(settledOf(args.Config, rel).config, rel)
		if _, joined := s.folders[strings.TrimPrefix(strings.TrimPrefix(args.Rel, rel), "/")]; joined {
			return true
		}
		if len(s.errs) > 0 {
			failed = append(failed, ancestor{rel, s.errs})
		}
		if common.HasBuildFile(args.Config, rel) {
			break
		}
	}
	for _, a := range failed {
		for _, e := range a.errs {
			common.FailRead(rep.Fail, languageName, a.rel, e.file, e.err)
		}
	}
	return len(failed) > 0
}

func (s span) join(args language.GenerateArgs) language.GenerateArgs {
	args.RegularFiles = slices.Clone(args.RegularFiles)
	for _, joined := range s.folders {
		args.RegularFiles = append(args.RegularFiles, joined.files...)
	}
	slices.Sort(args.RegularFiles)
	args.RegularFiles = slices.Compact(args.RegularFiles)
	return args
}

func (s span) setFileRefs(args language.GenerateArgs, r *rule.Rule, refs map[string][]string) error {
	entries := common.NewEntries(args, zigKinds)
	if entries.Kept(r, "extra_srcs") {
		return nil
	}
	for _, file := range slices.Sorted(maps.Keys(refs)) {
		for _, raw := range refs[file] {
			if err := s.checkImport(args, file, raw); err != nil {
				return err
			}
		}
	}
	existing := entries.Existing(r)
	return entries.SetFileRefs(r, "extra_srcs", SupportedExts, refs, func(file string) bool {
		return existing != nil && s.released(existing)[path.Dir(file)]
	})
}

func (s span) checkImport(args language.GenerateArgs, file, raw string) error {
	ref, inside := resolveRef(file, raw)
	if !inside || !isSupported(ref) {
		return nil
	}
	in := path.Dir(ref)
	for _, dir := range foldersBelow(in) {
		blocker := s.folders[dir].blocker
		if blocker == "" {
			continue
		}
		return fmt.Errorf("%s imports %q, but %s needs its own rule, which makes that folder a package; move %s to another folder", file, raw, blocker, path.Base(blocker))
	}
	for _, dir := range foldersBelow(in) {
		if pkg := path.Join(args.Rel, dir); common.IsPackage(args.Config, pkg) {
			return fmt.Errorf("%s imports %q, but //%s is a package of its own; import its zig_library by name, or remove its BUILD file and the files that other rules list", file, raw, pkg)
		}
	}
	return nil
}
