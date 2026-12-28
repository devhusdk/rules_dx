package common

import (
	"io/fs"
	"os"
	"path"
	"slices"
	"sort"
	"strings"

	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
)

func IsErlangNifDir(c *config.Config, rel string) bool {
	return InsideProject(rel, []string{"c_src"}, func(dir string) bool {
		return IsFile(c, path.Join(dir, RebarConfig)) || AppSrcFile(c, dir) != ""
	})
}

func InsideProject(rel string, subdirs []string, isProject func(dir string) bool) bool {
	for dir := rel; dir != ""; {
		parent, base := path.Split(dir)
		parent = strings.TrimSuffix(parent, "/")
		if slices.Contains(subdirs, base) && isProject(parent) {
			return true
		}
		dir = parent
	}
	return false
}

func InMixOutput(c *config.Config, rel string) bool {
	return InsideProject(rel, []string{"deps", "_build"}, func(dir string) bool {
		return IsFile(c, path.Join(dir, ManifestName("hex")))
	})
}

func AppSrcFile(c *config.Config, rel string) string {
	src := path.Join(rel, "src")
	if !Exists(c, src) {
		return ""
	}
	entries, err := readDir(c, src)
	if err != nil {
		return ""
	}
	for _, e := range entries {
		if !e.IsDir() && strings.HasSuffix(e.Name(), ".app.src") {
			return path.Join(src, e.Name())
		}
	}
	return ""
}

func ProjectFiles(args language.GenerateArgs, dir, manifest string, keep func(name string) bool) ([]string, error) {
	var out []string
	err := WalkFollow(os.DirFS(args.Dir), dir, func(name string, isDir bool) error {
		if !isDir {
			if keep(name) {
				out = append(out, name)
			}
			return nil
		}
		nested := path.Join(args.Rel, name)
		if IsFile(args.Config, path.Join(nested, manifest)) || HasBuildFile(args.Config, nested) {
			return fs.SkipDir
		}
		return nil
	})
	sort.Strings(out)
	return out, err
}

func IsLocalPath(src string) bool {
	return src != "" && !strings.ContainsAny(src, ":\\") && !strings.HasPrefix(src, "/") && !strings.Contains("/"+src+"/", "/../")
}

func TestData(args language.GenerateArgs, dir, manifest, languageName string, rep Reporter, isSource func(file string) bool) ([]string, error) {
	return ProjectFiles(args, dir, manifest, func(file string) bool {
		return !strings.HasPrefix(path.Base(file), ".") && !isSource(file) &&
			!slices.Contains(args.Config.ValidBuildFileNames, path.Base(file)) && IsLocalPath(file) &&
			!GitIgnored(args.Config, path.Join(args.Rel, file), false, languageName, rep.Fail)
	})
}
