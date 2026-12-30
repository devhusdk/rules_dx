package python

import (
	"os"
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/resolve"
	"github.com/devhusdk/rules_dx/gazelle/common"
)

const cacheDir = "__pycache__"

func filesBesideSources(args language.GenerateArgs, rep common.Reporter) ([]string, error) {
	if args.Rel == "" {
		return nil, nil
	}
	isData := func(name string) bool {
		base := path.Base(name)
		file := path.Join(args.Rel, name)
		return !isPythonFile(base) && !isHidden(base) &&
			!slices.Contains(args.Config.ValidBuildFileNames, base) &&
			isTargetName(name) && common.IsFile(args.Config, file) &&
			!common.GitIgnored(args.Config, file, false, languageName, rep.Fail)
	}
	placedByOthers := common.PlacedByOthers(languageName)
	built := isBuiltExtension(args)
	var files []string
	for _, name := range args.RegularFiles {
		if isData(name) && !isProjectFile(name) && !isForeignSource(name) && !placedByOthers(name) && !built(name) {
			files = append(files, name)
		}
	}
	tree := common.SourceTree{FS: os.DirFS(args.Dir), Config: args.Config, Rel: args.Rel}
	for _, dir := range args.Subdirs {
		if dir == cacheDir || strings.HasPrefix(dir, ".") || common.IsPackage(args.Config, path.Join(args.Rel, dir)) {
			continue
		}
		below, err := tree.Tree(dir, func(string) bool { return true })
		if err != nil {
			return nil, err
		}
		if slices.ContainsFunc(below, isPythonFile) {
			continue
		}
		for _, name := range below {
			if isData(name) {
				files = append(files, name)
			}
		}
	}
	slices.Sort(files)
	return files, nil
}

func packagesWithData(args language.GenerateArgs) ([]string, error) {
	tree := common.SourceTree{FS: os.DirFS(args.Dir), Config: args.Config, Rel: args.Rel}
	var found []string
	for _, dir := range args.Subdirs {
		if dir == cacheDir || strings.HasPrefix(dir, ".") {
			continue
		}
		below, err := tree.TreeWithPackages(dir, func(string) bool { return true })
		if err != nil {
			return nil, err
		}
		for _, name := range below {
			if isPythonFile(name) || isProjectFile(name) || isForeignSource(name) || isHidden(path.Base(name)) || slices.Contains(args.Config.ValidBuildFileNames, path.Base(name)) {
				continue
			}
			top := ""
			for folder := range common.Ancestors(path.Join(args.Rel, path.Dir(name))) {
				if folder == args.Rel {
					break
				}
				if inPythonPackage(args.Config, folder) {
					top = folder
				}
			}
			if top != "" && !slices.Contains(found, top) {
				found = append(found, top)
			}
		}
	}
	return found, nil
}

// Why: Git can't store an empty folder, so a project keeps one with a placeholder that a test expects to find.
func isHidden(base string) bool {
	return strings.HasPrefix(base, ".") && base != ".gitkeep" && base != ".keep"
}

func isProjectFile(name string) bool {
	return name == "pyproject.toml" || strings.HasSuffix(name, ".lock")
}

func isForeignSource(name string) bool {
	return common.HasExt(name, []string{".bzl", ".c", ".cc", ".cpp", ".go", ".h", ".java", ".kt", ".rs"})
}

func isPythonFile(name string) bool {
	return common.HasExt(name, SupportedExts) || strings.HasSuffix(name, ".pyc")
}

func isTargetName(name string) bool {
	return !strings.HasPrefix(name, "@") && !strings.ContainsFunc(name, func(r rune) bool { return r == ':' || r == '\\' || r < ' ' || r == 0x7f })
}

func setData(entries *common.Entries, r *rule.Rule, files []string) {
	entries.Set(r, "data", files, ownsPytestLabel)
}

const outsideReadsKey = "dx_python_reads"

func readingKindInfo() rule.KindInfo {
	info := common.LibraryKindInfo("imports", "aspect_hints", "data")
	info.ResolveAttrs["data"] = true
	return info
}

func ownReads(args language.GenerateArgs, srcs []string, rep common.Reporter) (local, outside []string) {
	for _, src := range srcs {
		content, err := common.ReadSource(filepath.Join(args.Dir, filepath.FromSlash(src)))
		if err != nil {
			continue
		}
		for _, found := range ownPaths(content) {
			file := path.Join(args.Rel, path.Dir(src), found)
			name := strings.TrimPrefix(file, args.Rel+"/")
			if slices.Contains(srcs, name) || !common.IsReadableData(args.Config, file, languageName, rep.Fail) {
				continue
			}
			if pkg, held := common.PackageOf(args.Config, file, args.Rel); pkg == args.Rel {
				local = append(local, held)
			} else {
				outside = append(outside, file)
			}
		}
	}
	slices.Sort(outside)
	return local, slices.Compact(outside)
}

func resolveReads(c *config.Config, ix *resolve.RuleIndex, r *rule.Rule, from label.Label) {
	outside := common.As[[]string](r.PrivateAttr(outsideReadsKey))
	if len(outside) == 0 {
		return
	}
	data := r.AttrStrings("data")
	for _, file := range outside {
		if holder, held := common.HolderLabel(c, ix, file, from); held && !slices.Contains(data, holder) {
			data = append(data, holder)
		}
	}
	if len(data) > 0 {
		r.SetAttr("data", data)
	}
}
