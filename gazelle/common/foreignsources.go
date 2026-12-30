package common

import (
	"io/fs"
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	bzl "github.com/bazelbuild/buildtools/build"
)

const foreignSourceSuffix = ".compiled"

var dotnetSourceExts = []string{".cs", ".fs", ".fsi"}

type foreignSources struct {
	projectExt string
	exts       []string
	language   string
}

func foreignName(name string) bool { return strings.HasPrefix(name, "../") }

func (f foreignSources) include(c *config.Config, rel, include string) (string, bool) {
	name := path.Clean(strings.ReplaceAll(include, "\\", "/"))
	if !foreignName(name) || strings.ContainsAny(name, "*?$@;%") || !HasExt(name, f.exts) {
		return "", false
	}
	file := path.Join(rel, name)
	return file, !foreignName(file) && IsFile(c, file)
}

func (f foreignSources) join(args language.GenerateArgs) language.GenerateArgs {
	var added []string
	for _, project := range projectFiles(args) {
		if path.Ext(project) != f.projectExt {
			continue
		}
		read, err := readDotnetProject(absPath(args.Config, project))
		if err != nil {
			continue
		}
		for _, item := range read.Items {
			for _, source := range item.Compiles {
				if _, ok := f.include(args.Config, args.Rel, source.Include); ok {
					added = append(added, path.Clean(strings.ReplaceAll(source.Include, "\\", "/")))
				}
			}
		}
	}
	if len(added) > 0 {
		args.RegularFiles = UnionStrings(args.RegularFiles, added)
	}
	return args
}

func (f foreignSources) index(c *config.Config, fail FailFunc) map[string][]string {
	return Cached(c, "foreign sources", f.projectExt, func() map[string][]string {
		found := make(map[string][]string)
		err := WalkSources(c, f.language, fail, func(rel string) error {
			if path.Ext(rel) != f.projectExt || excludedBelow(c, parentDir(rel))(rel) {
				return nil
			}
			read, err := readDotnetProject(absPath(c, rel))
			if err != nil {
				NoteSkipped(f.language, rel, err)
				return nil
			}
			dir := parentDir(rel)
			for _, item := range read.Items {
				for _, source := range item.Compiles {
					file, ok := f.include(c, dir, source.Include)
					if !ok {
						continue
					}
					pkg, name := f.exportingPackage(c, fail, file)
					if !slices.Contains(found[pkg], name) {
						found[pkg] = append(found[pkg], name)
					}
				}
			}
			return nil
		})
		if err != nil {
			ReportUnread(f.language, "", ".", err)
		}
		for _, names := range found {
			slices.Sort(names)
		}
		return found
	})
}

func holdsDotnetProject(c *config.Config, rel string) bool {
	entries, err := readDir(c, rel)
	return err == nil && slices.ContainsFunc(entries, func(e fs.DirEntry) bool {
		return !e.IsDir() && slices.Contains(dotnetProjectExts, path.Ext(e.Name()))
	})
}

func (f foreignSources) exportingPackage(c *config.Config, fail FailFunc, file string) (string, string) {
	skipped := func(dir string) bool { return Excluded(c, dir) || GitIgnored(c, dir, true, f.language, fail) }
	for dir := parentDir(file); dir != ""; dir = parentDir(dir) {
		if HasBuildFile(c, dir) || holdsDotnetProject(c, dir) && !skipped(dir) {
			return dir, strings.TrimPrefix(file, dir+"/")
		}
	}
	pkg := parentDir(file)
	for pkg != "" && skipped(pkg) {
		pkg = parentDir(pkg)
	}
	return pkg, strings.TrimPrefix(strings.TrimPrefix(file, pkg), "/")
}

func (f foreignSources) label(c *config.Config, fail FailFunc, rel, name string) string {
	pkg, inside := f.exportingPackage(c, fail, path.Join(rel, name))
	return "//" + pkg + ":" + inside + foreignSourceSuffix
}

func foreignFile(src string) (string, bool) {
	label, ok := strings.CutPrefix(src, "//")
	if !ok {
		return "", false
	}
	pkg, name, ok := strings.Cut(label, ":")
	if !ok {
		return "", false
	}
	name, ok = strings.CutSuffix(name, foreignSourceSuffix)
	return filepath.ToSlash(path.Join(pkg, name)), ok
}

func exportedSource(src string) bool {
	file, ok := foreignFile(src)
	return ok && slices.Contains(dotnetSourceExts, path.Ext(file))
}

func (f foreignSources) relabel(c *config.Config, fail FailFunc, rel string, result language.GenerateResult) {
	for _, r := range result.Gen {
		srcs := r.Attr("srcs")
		if srcs == nil {
			continue
		}
		bzl.Walk(srcs, func(e bzl.Expr, _ []bzl.Expr) {
			if s, ok := e.(*bzl.StringExpr); ok && foreignName(s.Value) {
				s.Value = f.label(c, fail, rel, s.Value)
			}
		})
	}
}

func (f foreignSources) export(args language.GenerateArgs, fail FailFunc, result *language.GenerateResult) {
	wanted := make(map[string]bool)
	for _, file := range f.index(args.Config, fail)[args.Rel] {
		name := file + foreignSourceSuffix
		wanted[name] = true
		if ExistingRule(args.File, filegroupKind, name) != nil {
			continue
		}
		r := rule.NewRule(filegroupKind, name)
		r.SetAttr("srcs", []string{file})
		r.SetAttr("visibility", []string{"//visibility:public"})
		result.Gen = append(result.Gen, r)
		result.Imports = append(result.Imports, nil)
	}
	if args.File == nil {
		return
	}
	for _, old := range args.File.Rules {
		file, generated := strings.CutSuffix(old.Name(), foreignSourceSuffix)
		if old.Kind() != filegroupKind || !generated || !HasExt(file, f.exts) || wanted[old.Name()] || old.ShouldKeep() {
			continue
		}
		old.DelAttr("srcs")
		result.Empty = append(result.Empty, rule.NewRule(filegroupKind, old.Name()))
	}
}

func (f foreignSources) compiledElsewhere(c *config.Config, fail FailFunc, rel string, files []string) []string {
	exported := f.index(c, fail)[rel]
	if len(exported) == 0 {
		return files
	}
	return slices.DeleteFunc(slices.Clone(files), func(name string) bool { return slices.Contains(exported, name) })
}
