package common

import (
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/buildtools/build"
)

const ToolConfigKind = "dx_tool_config"

var configKinds = []string{ToolConfigKind, "dart_config"}

type BoundConfig struct {
	Name string
	Tool string
	File string
}

func BoundConfigs(args language.GenerateArgs) []BoundConfig {
	kinds := registeredKinds()
	defer OriginalKinds(args, kinds)()
	var bound []BoundConfig
	for _, r := range MergedRules(args) {
		if !slices.Contains(configKinds, r.Kind()) {
			continue
		}
		for _, file := range LocalSources(args.File, r, "src") {
			bound = append(bound, BoundConfig{Name: r.Name(), Tool: r.AttrString("tool"), File: path.Clean(file)})
		}
	}
	return bound
}

const configLibrarySuffix = "_file"

func ConfigLibraryName(config string) string { return config + configLibrarySuffix }

func IsConfigLibrary(r *rule.Rule) bool { return hintsOwnConfig(r, r.Attr("aspect_hints")) }

func hintsOwnConfig(r *rule.Rule, hints build.Expr) bool {
	config, named := strings.CutSuffix(r.Name(), configLibrarySuffix)
	return named && hints != nil && SameExpr(hints, rule.ExprFromValue([]string{":" + config}))
}

const familiesFlag = "common --repo_env=DX_FAMILIES="

const FamiliesFile = ".dx/bazelrc"

func BindsRootConfigs(c *config.Config) (bool, error) {
	rc, err := ReadOptional(filepath.Join(c.RepoRoot, filepath.FromSlash(FamiliesFile)))
	if err != nil {
		return false, err
	}
	for line := range strings.Lines(string(rc)) {
		if strings.HasPrefix(line, familiesFlag) {
			return true, nil
		}
	}
	return false, nil
}
