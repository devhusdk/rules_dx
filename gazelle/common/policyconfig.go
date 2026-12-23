package common

import (
	"os"
	"path/filepath"
	"strings"

	"github.com/bazelbuild/bazel-gazelle/config"
)

const ToolConfigKind = "dx_tool_config"

const familiesFlag = "common --repo_env=DX_FAMILIES="

func BindsRootConfigs(c *config.Config) bool {
	rc, err := os.ReadFile(filepath.Join(c.RepoRoot, ".dx", "bazelrc"))
	if err != nil {
		return false
	}
	for line := range strings.Lines(string(rc)) {
		if strings.HasPrefix(line, familiesFlag) {
			return true
		}
	}
	return false
}
