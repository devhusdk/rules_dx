package dispatch

import (
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/bazelbuild/bazel-gazelle/rule"
)

var crateHubRepos = []string{"@crates//", "@dx_crates//"}

func TestGazelleBinaryPackagesLoadNoCrateHub(t *testing.T) {
	packages := append([]string{"common", "dispatch"}, registeredPackages...)
	for _, pkg := range packages {
		path := filepath.Join("..", pkg, "BUILD.bazel")
		data, err := os.ReadFile(path)
		if err != nil {
			t.Fatalf("read %s: %v", path, err)
		}
		f, err := rule.LoadData(path, "gazelle/"+pkg, data)
		if err != nil {
			t.Fatalf("parse %s: %v", path, err)
		}
		for _, load := range f.Loads {
			for _, repo := range crateHubRepos {
				if strings.HasPrefix(load.Name(), repo) {
					t.Errorf("gazelle/%s/BUILD.bazel loads %s; every generate run loads this package, so the crate hub would be fetched and resolved on each one", pkg, load.Name())
				}
			}
		}
	}
}
