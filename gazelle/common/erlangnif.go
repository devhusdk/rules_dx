package common

import (
	"path"
	"slices"
	"strings"

	"github.com/bazelbuild/bazel-gazelle/config"
)

func IsErlangNifDir(c *config.Config, rel string) bool {
	return InsideProject(c, rel, []string{"c_src"}, func(dir string) bool {
		return IsFile(c, path.Join(dir, "rebar.config")) || AppSrcFile(c, dir) != ""
	})
}

func InsideProject(c *config.Config, rel string, subdirs []string, isProject func(dir string) bool) bool {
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

func AppSrcFile(c *config.Config, rel string) string {
	src := path.Join(rel, "src")
	if !Exists(c, src) {
		return ""
	}
	entries, _ := readDir(c, src)
	for _, e := range entries {
		if !e.IsDir() && strings.HasSuffix(e.Name(), ".app.src") {
			return path.Join(src, e.Name())
		}
	}
	return ""
}
