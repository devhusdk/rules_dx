package common

import (
	"encoding/json"
	"path"
	"strings"

	"github.com/bazelbuild/bazel-gazelle/config"
)

func IsPnpmWorkspaceMember(c *config.Config, rel string) bool {
	if rel == "" || c == nil || c.RepoRoot == "" || !IsFile(c, path.Join(rel, npmManifestFile)) {
		return false
	}
	for dir := range Parents(rel) {
		if IsFile(c, path.Join(dir, npmLockFile)) {
			sub := strings.TrimPrefix(strings.TrimPrefix(rel, dir), "/")
			patterns := Cached(c, "npm workspace", dir, func() []string { return workspacePatterns(c, dir) })
			if matchesWorkspace(patterns, sub) {
				return true
			}
		}
	}
	return false
}

func workspacePatterns(c *config.Config, dir string) []string {
	var patterns []string
	if data, err := ReadSource(absPath(c, path.Join(dir, "pnpm-workspace.yaml"))); err == nil {
		inPackages := false
		for _, line := range strings.Split(string(data), "\n") {
			trimmed := strings.TrimSpace(line)
			switch {
			case strings.HasPrefix(line, "packages:"):
				rest := strings.TrimSpace(cutComment(strings.TrimPrefix(line, "packages:")))
				inPackages = false
				if strings.HasPrefix(rest, "[") {
					for _, part := range strings.Split(strings.TrimSuffix(strings.TrimPrefix(rest, "["), "]"), ",") {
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
	}
	pkg, _ := readPackageJSON(c, path.Join(dir, npmManifestFile))
	var list []string
	var obj struct {
		Packages []string `json:"packages"`
	}
	if json.Unmarshal(pkg.Workspaces, &list) == nil {
		patterns = append(patterns, list...)
	} else if json.Unmarshal(pkg.Workspaces, &obj) == nil {
		patterns = append(patterns, obj.Packages...)
	}
	return patterns
}

func cutComment(s string) string {
	if i := strings.Index(s, " #"); i >= 0 {
		return s[:i]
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
		if matchSegments(strings.Split(p, "/"), strings.Split(rel, "/")) {
			matched = !negate
		}
	}
	return matched
}

func matchSegments(pat, segs []string) bool {
	if len(pat) == 0 {
		return len(segs) == 0
	}
	if pat[0] == "**" {
		for i := 0; i <= len(segs); i++ {
			if matchSegments(pat[1:], segs[i:]) {
				return true
			}
		}
		return false
	}
	if len(segs) == 0 {
		return false
	}
	if ok, _ := path.Match(pat[0], segs[0]); !ok {
		return false
	}
	return matchSegments(pat[1:], segs[1:])
}
