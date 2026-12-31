package common

import (
	"io/fs"
	"os"
	"path"
	"path/filepath"
	"regexp"
	"slices"
	"sort"
	"strings"

	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
)

var erlangMkInclude = regexp.MustCompile(`(?m)^-?include[ \t].*erlang\.mk\b`)

func IncludesErlangMk(makefile []byte) bool { return erlangMkInclude.Match(makefile) }

func IsErlangMkProject(c *config.Config, dir string) bool {
	makefile := path.Join(dir, "Makefile")
	if !IsFile(c, makefile) || IsFile(c, path.Join(dir, ManifestName("hex"))) {
		return false
	}
	content, err := ReadSource(filepath.Join(c.RepoRoot, filepath.FromSlash(makefile)))
	return err == nil && IncludesErlangMk(content)
}

func isErlangProject(c *config.Config, dir string) bool {
	return IsFile(c, path.Join(dir, RebarConfig)) || AppSrcFile(c, dir) != "" || IsErlangMkProject(c, dir)
}

func IsErlangNifDir(c *config.Config, rel string) bool {
	return InsideProject(rel, []string{"c_src"}, func(dir string) bool { return isErlangProject(c, dir) })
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
