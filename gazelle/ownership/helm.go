package ownership

import (
	"fmt"
	"io/fs"
	"os"
	"path"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
)

const (
	helmKind      = "helm_library"
	helmTarget    = "helm"
	helmManifest  = "Chart.yaml"
	helmSubcharts = "subcharts"
)

var helmRootFolders = []string{"charts", "crds", "templates"}

func isChartDir(c *config.Config, rel string) bool {
	manifest := path.Join(rel, helmManifest)
	return common.IsFile(c, manifest) && !common.Excluded(c, manifest)
}

func chartRoot(c *config.Config, rel string) (string, bool) {
	root, found := "", false
	for dir := range common.Ancestors(rel) {
		if isChartDir(c, dir) && (!found || strings.HasPrefix(root, path.Join(dir, "charts")+"/")) {
			root, found = dir, true
		}
	}
	return root, found
}

func inChart(c *config.Config, root, folder string) bool {
	if root == "" && !slices.Contains(helmRootFolders, strings.Split(folder, "/")[0]) {
		return false
	}
	if strings.HasPrefix(path.Base(folder), ".") {
		return false
	}
	rel := path.Join(root, folder)
	if nested, ok := chartRoot(c, rel); !ok || nested != root {
		return false
	}
	return !common.HasBuildFile(c, rel) && !slices.ContainsFunc(workspaceFiles, func(name string) bool { return common.Exists(c, path.Join(rel, name)) })
}

func chartOwner(c *config.Config, rel string) (string, bool) {
	root, ok := chartRoot(c, rel)
	if !ok || root == rel {
		return "", false
	}
	folder := strings.TrimPrefix(strings.TrimPrefix(rel, root), "/")
	for current := folder; current != "."; current = path.Dir(current) {
		if !inChart(c, root, current) {
			return "", false
		}
	}
	return fmt.Sprintf("//%s:%s", root, helmTarget), true
}

func isSubchartArchive(name string) bool {
	return path.Ext(name) == ".tgz" && path.Base(path.Dir(name)) == "charts" && path.Dir(path.Dir(name)) == "."
}

func chartFiles(args language.GenerateArgs, rep common.Reporter) (srcs, subcharts []string) {
	if root, ok := chartRoot(args.Config, args.Rel); !ok || root != args.Rel {
		return nil, nil
	}
	add := func(name string) {
		base := path.Base(name)
		rel := path.Join(args.Rel, name)
		switch {
		case slices.Contains(args.Config.ValidBuildFileNames, base), slices.Contains(workspaceFiles, name), name == moduleLockFile, strings.HasPrefix(base, ".") && base != ".helmignore":
		case common.Excluded(args.Config, rel), common.GitIgnored(args.Config, rel, false, languageName, rep.Fail):
		case isSubchartArchive(name):
			subcharts = append(subcharts, name)
		case path.Ext(name) != ".tgz":
			srcs = append(srcs, name)
		}
	}
	for _, name := range args.RegularFiles {
		if !strings.Contains(name, "/") {
			add(name)
		}
	}
	err := common.WalkFollow(os.DirFS(args.Dir), ".", func(name string, dir bool) error {
		switch {
		case name == ".":
		case dir:
			rel := path.Join(args.Rel, name)
			if !inChart(args.Config, args.Rel, name) || common.Excluded(args.Config, rel) || common.GitIgnored(args.Config, rel, true, languageName, rep.Fail) {
				return fs.SkipDir
			}
		case strings.Contains(name, "/"):
			add(name)
		}
		return nil
	})
	if err != nil {
		common.FailRead(rep.Fail, languageName, args.Rel, ".", err)
	}
	slices.Sort(srcs)
	slices.Sort(subcharts)
	return srcs, subcharts
}

func sharedWithChart(args language.GenerateArgs, name string) bool {
	_, ok := chartRoot(args.Config, path.Join(args.Rel, path.Dir(name)))
	return ok && isLeftover("markdown")(name)
}
