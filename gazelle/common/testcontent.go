package common

import (
	"path"

	"github.com/bazelbuild/bazel-gazelle/config"
)

func inTestLocation(dir string) bool {
	return !inMainSourceSet(dir) && (inTestSourceSet(dir) || InTestFolder(dir))
}

func underMaven(c *config.Config, dir string) bool {
	for {
		if exists, isDir, err := pathKind(c, path.Join(dir, pomFile)); err == nil && exists && !isDir {
			return true
		}
		if dir == "" || dir == "." {
			return false
		}
		dir = path.Dir(dir)
	}
}

func testsByContent(c *config.Config, file string) bool {
	dir := path.Dir(file)
	return inTestLocation(dir) && !underMaven(c, dir)
}

func (p ParsedSource) declaresTests() bool { return p.TestCases && !p.TestHelper }
