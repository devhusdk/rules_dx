package common

import "github.com/bazelbuild/bazel-gazelle/config"

type corpusConfig interface{ CorpusEnabled() bool }

func CorpusEnabled(c *config.Config) bool {
	cfg, ok := c.Exts["rust"].(corpusConfig)
	return ok && cfg.CorpusEnabled()
}
