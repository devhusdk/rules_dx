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
	"go.yaml.in/yaml/v3"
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

func (l *protoLang) importRoot(c *config.Config, pkg, written string) string {
	_, _, folder := sourceFolder(pkg)
	if written != "" && written != "/" && written != "/"+folder && within(pkg, stripRoot(written, pkg)) {
		return written
	}
	if root := l.bufRoot(c, pkg); root != "" {
		return "/" + root
	}
	if folder == "" || common.Cached(c, "proto root imports", folder, func() bool { return l.importsFromRoot(c, folder) }) {
		return "/"
	}
	return "/" + folder
}

func (l *protoLang) bufRoot(c *config.Config, pkg string) string {
	longest := ""
	for dir := range common.Ancestors(pkg) {
		for _, root := range common.Cached(c, "buf roots", dir, func() []string { return l.bufRoots(c, dir) }) {
			if len(root) > len(longest) && within(pkg, root) {
				longest = root
			}
		}
	}
	return longest
}

func (l *protoLang) bufRoots(c *config.Config, dir string) []string {
	var roots []string
	for _, name := range []string{"buf.work.yaml", "buf.yaml"} {
		content, err := common.ReadOptional(filepath.Join(c.RepoRoot, dir, name))
		var buf struct {
			Directories []string
			Modules     []struct{ Path string }
		}
		if err == nil && content != nil {
			err = yaml.Unmarshal(content, &buf)
		}
		if err != nil {
			l.FailRead(dir, name, err)
			continue
		}
		for _, module := range buf.Modules {
			buf.Directories = append(buf.Directories, module.Path)
		}
		if content != nil && name == "buf.yaml" && len(buf.Modules) == 0 {
			buf.Directories = append(buf.Directories, ".")
		}
		for _, sub := range buf.Directories {
			if root := path.Join(dir, sub); root != "." {
				roots = append(roots, root)
			}
		}
	}
	return roots
}

func within(pkg, root string) bool {
	return root == "" || root == "." || pkg == root || strings.HasPrefix(pkg, root+"/")
}

func stripRoot(strip, pkg string) string {
	root, absolute := strings.CutPrefix(strip, "/")
	if !absolute {
		root = path.Join(pkg, strip)
	}
	return path.Clean(root)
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
	root := stripRoot(strip, pkg)
	if root == "." {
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
