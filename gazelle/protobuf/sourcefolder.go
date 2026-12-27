package protobuf

import (
	"io/fs"
	"os"
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
)

const stripAttr = "strip_import_prefix"

func sourceFolder(pkg string) (module, set, folder string) {
	dirs := strings.Split(pkg, "/")
	for i, dir := range dirs {
		if dir != "src" || i+2 >= len(dirs) {
			continue
		}
		if (dirs[i+1] == "main" || dirs[i+1] == "test") && (dirs[i+2] == "proto" || dirs[i+2] == "protobuf") {
			return path.Join(dirs[:i]...), dirs[i+1], path.Join(dirs[:i+3]...)
		}
	}
	return "", "", ""
}

func (l *protoLang) importRoot(c *config.Config, pkg string) string {
	_, _, folder := sourceFolder(pkg)
	if folder == "" || common.Cached(c, "proto root imports", folder, func() bool { return l.importsFromRoot(c, folder) }) {
		return "/"
	}
	return "/" + folder
}

func (l *protoLang) importsFromRoot(c *config.Config, folder string) bool {
	found := false
	err := common.WalkFollow(os.DirFS(filepath.Join(c.RepoRoot, folder)), ".", func(name string, dir bool) error {
		rel := path.Join(folder, name)
		if common.Excluded(c, rel) {
			if dir {
				return fs.SkipDir
			}
			return nil
		}
		if found || dir || !common.HasExt(name, SupportedExts) {
			return nil
		}
		file := l.source(c, "", rel)
		if slices.ContainsFunc(slices.Concat(file.Imports, file.OptionImports), func(imp string) bool { return strings.HasPrefix(imp, folder+"/") }) {
			found = true
		}
		return nil
	})
	if err != nil {
		l.FailRead(folder, ".", err)
	}
	return found
}

func importPath(r *rule.Rule, pkg, file string) string {
	strip := r.AttrString(stripAttr)
	if strip == "" {
		return file
	}
	root, absolute := strings.CutPrefix(strip, "/")
	if !absolute {
		root = path.Join(pkg, strip)
	}
	if root = path.Clean(root); root == "." {
		return file
	}
	return strings.TrimPrefix(file, root+"/")
}

func pickSourceFolder(from label.Label, providers, _, _ []label.Label) []label.Label {
	module, _, own := sourceFolder(from.Pkg)
	for _, matches := range []func(in, set, folder string) bool{
		func(_, _, folder string) bool { return own != "" && folder == own },
		func(in, set, _ string) bool { return own != "" && in == module && set == "main" },
		func(_, _, folder string) bool { return folder == "" },
	} {
		var chosen []label.Label
		for _, provider := range providers {
			if matches(sourceFolder(provider.Pkg)) {
				chosen = append(chosen, provider)
			}
		}
		if len(chosen) == 1 {
			return chosen
		}
		if len(chosen) > 1 {
			return nil
		}
	}
	return nil
}
