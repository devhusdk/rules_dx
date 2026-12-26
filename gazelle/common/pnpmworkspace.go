package common

import (
	"path"
	"slices"
	"strings"

	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/rule"
)

func IsPnpmWorkspaceMember(c *config.Config, rel string) (bool, error) {
	if rel == "" || c == nil || c.RepoRoot == "" {
		return false, nil
	}
	if found, err := HasManifest(c, path.Join(rel, npmManifestFile)); !found {
		return false, err
	}
	for dir := range Parents(rel) {
		locked, err := HasManifest(c, path.Join(dir, npmLockFile))
		if err != nil {
			return false, err
		}
		if locked {
			sub := strings.TrimPrefix(strings.TrimPrefix(rel, dir), "/")
			workspace := Cached(c, "npm workspace", dir, func() npmWorkspace { return readNpmWorkspace(c, dir) })
			if workspace.err != nil {
				return false, workspace.err
			}
			if matchesWorkspace(workspace.patterns, sub) {
				return true, nil
			}
		}
	}
	return false, nil
}

func DropPackageWithoutManifest(args language.GenerateArgs, kinds map[string]rule.KindInfo, result language.GenerateResult, kind, name string) language.GenerateResult {
	existing := ExistingRule(args.File, kind, name)
	if existing == nil || HasComputedSources(existing) {
		return result
	}
	srcs := existing.AttrStrings("srcs")
	entries := NewEntries(args, kinds)
	if entries.Unedited(existing) && slices.Contains(srcs, npmManifestFile) && !slices.ContainsFunc(srcs, func(src string) bool {
		return !entries.Gone(src) && (entries.classify(src) != LabelEntry || entries.generated(src))
	}) {
		result.Empty = append(result.Empty, rule.NewRule(kind, name))
	}
	return result
}

type npmWorkspace struct {
	patterns []string
	err      error
}

func readNpmWorkspace(c *config.Config, dir string) npmWorkspace {
	var patterns []string
	err := ReadManifest(c.RepoRoot, path.Join(dir, "pnpm-workspace.yaml"), func(content []byte) error {
		patterns = workspacePatterns(string(content))
		return nil
	})
	if err != nil {
		return npmWorkspace{err: err}
	}
	pkg, err := readPackageJSON(c, path.Join(dir, npmManifestFile))
	return npmWorkspace{append(patterns, pkg.Workspaces...), err}
}

func workspacePatterns(yaml string) []string {
	var patterns []string
	inPackages := false
	for line := range strings.SplitSeq(yaml, "\n") {
		trimmed := strings.TrimSpace(line)
		switch {
		case strings.HasPrefix(line, "packages:"):
			rest := strings.TrimSpace(cutComment(strings.TrimPrefix(line, "packages:")))
			inPackages = false
			if after, ok := strings.CutPrefix(rest, "["); ok {
				for part := range strings.SplitSeq(strings.TrimSuffix(after, "]"), ",") {
					if item := cleanWorkspaceItem(part); item != "" {
						patterns = append(patterns, item)
					}
				}
			} else {
				inPackages = true
			}
		case inPackages && strings.HasPrefix(trimmed, "- "):
			if item := cleanWorkspaceItem(trimmed[2:]); item != "" {
				patterns = append(patterns, item)
			}
		case inPackages && trimmed != "" && !strings.HasPrefix(trimmed, "#") && !strings.HasPrefix(line, " "):
			inPackages = false
		}
	}
	return patterns
}

func cutComment(s string) string {
	if before, _, ok := strings.Cut(s, " #"); ok {
		return before
	}
	return s
}

func cleanWorkspaceItem(s string) string {
	return strings.Trim(strings.TrimSpace(cutComment(s)), `'"`)
}

func matchesWorkspace(patterns []string, rel string) bool {
	matched := false
	for _, p := range patterns {
		negate := strings.HasPrefix(p, "!")
		p = strings.Trim(strings.TrimPrefix(p, "!"), "/")
		p = strings.TrimPrefix(p, "./")
		if MatchGlob(p, rel) {
			matched = !negate
		}
	}
	return matched
}
