package common

import (
	"path"

	"github.com/bazelbuild/bazel-gazelle/config"
)

var denoConfigs = []string{"deno.json", "deno.jsonc"}

func NoticeRunByDeno(c *config.Config, rel string, sources []string) bool {
	for dir := range Ancestors(rel) {
		if IsFile(c, path.Join(dir, npmManifestFile)) {
			return false
		}
		for _, name := range denoConfigs {
			file := path.Join(dir, name)
			if !IsFile(c, file) {
				continue
			}
			for _, src := range sources {
				NoticeSkippedFile(path.Join(rel, src), "gets no generated rule: Deno runs it ("+file+"), and dx has no Deno runner")
			}
			return true
		}
	}
	return false
}
