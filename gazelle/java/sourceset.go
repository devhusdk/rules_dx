package java

import (
	"path"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazelbuild/bazel-gazelle/config"
)

var projectSets = &common.SourceSets{Base: joinedBase, Roots: joinedRoots}

func joinedBase(_ *config.Config, root string) string { return path.Dir(root) }

func joinedRoots(_ *config.Config, base string) []string {
	if path.Base(path.Dir(base)) != "src" {
		return nil
	}
	return []string{languageName, common.JavaTemplates}
}
