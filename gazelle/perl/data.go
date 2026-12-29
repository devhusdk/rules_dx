package perl

import (
	"io/fs"
	"path"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/devhusdk/rules_dx/gazelle/common"
)

const filegroupKind = "filegroup"

func dataFilter(args language.GenerateArgs, rep common.Reporter) (func(name string) bool, error) {
	programs, err := packagePrograms(args)
	placedByOthers := common.PlacedByOthers(languageName)
	return func(name string) bool {
		file := path.Join(args.Rel, name)
		return !isSupported(name) && (slices.Contains(strings.Split(path.Dir(file), "/"), testDir) || !strings.HasPrefix(path.Base(name), ".")) &&
			!slices.Contains(args.Config.ValidBuildFileNames, name) &&
			!slices.ContainsFunc(programs, func(program common.Program) bool { return program.Source == name }) &&
			!placedByOthers(name) && common.IsFile(args.Config, file) &&
			!inNestedPackage(args, name) && !common.GitIgnored(args.Config, file, false, languageName, rep.Fail)
	}, err
}

func filesBesideModules(args language.GenerateArgs, tree common.SourceTree, srcs []string, rep common.Reporter) ([]string, error) {
	keep, err := dataFilter(args, rep)
	if err != nil {
		return nil, err
	}
	dirs := []string{libDir, "environments", "public", "templates", "views"}
	files, err := settingsFiles(args, srcs)
	if err != nil {
		return nil, err
	}
	files = slices.DeleteFunc(files, func(name string) bool { return !keep(name) })
	if slices.Contains(strings.Split(args.Rel, "/"), libDir) {
		dirs = slices.DeleteFunc(slices.Clone(args.Subdirs), func(dir string) bool { return dir == testDir })
		files = slices.DeleteFunc(slices.Clone(args.RegularFiles), func(name string) bool { return !keep(name) })
	}
	tree.Hidden = slices.Contains(strings.Split(args.Rel, "/"), testDir)
	for _, dir := range dirs {
		below, treeErr := tree.Tree(dir, keep)
		if treeErr != nil {
			return nil, treeErr
		}
		files = append(files, below...)
	}
	slices.Sort(files)
	return slices.Compact(files), nil
}

func isTargetName(name string) bool {
	return !strings.HasPrefix(name, "@") && !strings.ContainsFunc(name, func(r rune) bool { return r == ':' || r == '\\' || r < ' ' || r == 0x7f })
}

func inNestedPackage(args language.GenerateArgs, name string) bool {
	for dir := path.Dir(name); dir != "."; dir = path.Dir(dir) {
		if common.IsPackage(args.Config, path.Join(args.Rel, dir)) {
			return true
		}
	}
	return false
}

func unlistedData(args language.GenerateArgs, libName string, files []string) []string {
	listed := filesOfOthers(args.File, libName)
	files = slices.DeleteFunc(slices.Clone(files), func(name string) bool {
		if !listed[name] && !isTargetName(name) {
			common.NoticeSkippedFile(path.Join(args.Rel, name), "is not in the data of the perl_library: Bazel does not accept its name; rename it if your code reads it")
			return true
		}
		return listed[name]
	})
	slices.Sort(files)
	return files
}

func setLibraryData(args language.GenerateArgs, lib *rule.Rule, files []string) {
	common.NewEntries(args, perlKinds).Set(lib, "data", files, func(entry string, kind common.EntryKind) bool {
		name, local := common.LocalSource(args.Rel, entry)
		return kind == common.MissingEntry || kind == common.FileEntry && local && inNestedPackage(args, path.Clean(name))
	})
}

func filesOfOthers(file *rule.File, libName string) map[string]bool {
	listed := make(map[string]bool)
	if file == nil {
		return listed
	}
	for _, r := range file.Rules {
		attrs := []string{"srcs"}
		switch r.Kind() {
		case filegroupKind, BinaryKind, TestKind, benchKind:
		case LibraryKind:
			attrs = append(attrs, "data")
		default:
			continue
		}
		if r.Name() == libName {
			continue
		}
		for _, attr := range attrs {
			for _, name := range common.LocalSources(file, r, attr) {
				listed[path.Clean(name)] = true
			}
		}
	}
	return listed
}

func moduleRoot(rel string) string {
	if slices.Contains(strings.Split(rel, "/"), libDir) {
		return rel
	}
	return path.Join(rel, libDir)
}

func holdsModules(c *config.Config, root string) bool {
	return common.Cached(c, "perl modules below", root, func() bool {
		found := false
		err := common.WalkDir(c, root, func(_ string, entry fs.DirEntry, err error) error {
			if err == nil && !entry.IsDir() && isSupported(entry.Name()) {
				found = true
				return fs.SkipAll
			}
			return err
		})
		return err == nil && found
	})
}
