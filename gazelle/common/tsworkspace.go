package common

import (
	"fmt"
	"io/fs"
	"os"
	"path"
	"path/filepath"
	"strings"

	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/tailscale/hujson"
)

type npmMembers struct {
	dirs map[string]string
	err  error
}

func workspaceExtends(c *config.Config, dir, ext string) (string, bool, error) {
	rel, ok := workspaceRel(c.RepoRoot, dir)
	if !ok {
		return "", false, nil
	}
	name := NpmPackageName(ext)
	for root := range Ancestors(rel) {
		members := Cached(c, "npm members", root, func() npmMembers { return readNpmMembers(c, root) })
		if members.err != nil {
			return "", false, members.err
		}
		if member, found := members.dirs[name]; found {
			return memberConfig(c, member, strings.TrimPrefix(ext, name))
		}
	}
	return "", false, nil
}

func readNpmMembers(c *config.Config, root string) npmMembers {
	workspace := Cached(c, "npm workspace", root, func() npmWorkspace { return readNpmWorkspace(c, root) })
	depth := workspaceDepth(workspace.patterns)
	if workspace.err != nil || depth == 0 {
		return npmMembers{err: workspace.err}
	}
	members := npmMembers{dirs: map[string]string{}}
	members.err = WalkFollow(os.DirFS(absPath(c, root)), ".", func(name string, dir bool) error {
		if !dir {
			return nil
		}
		rel := path.Join(root, name)
		if base := path.Base(name); base == "node_modules" || strings.HasPrefix(base, ".") || Excluded(c, rel) {
			return fs.SkipDir
		}
		if matchesWorkspace(workspace.patterns, name) {
			manifest, err := readPackageJSON(c, path.Join(rel, npmManifestFile))
			if err != nil {
				return err
			}
			if manifest.Name != "" {
				members.dirs[manifest.Name] = rel
			}
		}
		if strings.Count(name, "/")+1 >= depth {
			return fs.SkipDir
		}
		return nil
	})
	return members
}

func memberConfig(c *config.Config, member, subpath string) (string, bool, error) {
	manifest, err := readPackageJSON(c, path.Join(member, npmManifestFile))
	if err != nil {
		return "", false, err
	}
	if len(manifest.Exports) > 0 && string(manifest.Exports) != "null" {
		exports, parseErr := hujson.Parse(manifest.Exports)
		if parseErr != nil {
			return "", false, fmt.Errorf("//%s: exports: %w", path.Join(member, npmManifestFile), parseErr)
		}
		subpath = exportedFile(exports, "."+subpath, exportConditions[1])
		if subpath == "" {
			return "", false, nil
		}
	}
	return existingConfigFile(filepath.Join(absPath(c, member), filepath.FromSlash(subpath)))
}
