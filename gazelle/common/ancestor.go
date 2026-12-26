package common

import (
	"fmt"
	"maps"
	"path"
	"path/filepath"
	"slices"
	"sort"
	"sync"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/buildtools/build"
)

func AncestorOwner(c *config.Config, rel string) (string, bool) {
	for dir := range Parents(rel) {
		if name, ok := claimedDirs(c, dir)[rel]; ok {
			return fmt.Sprintf("//%s:%s", dir, name), true
		}
	}
	return "", false
}

func claimedDirs(c *config.Config, dir string) map[string]string {
	return Cached(c, "claims", dir, func() map[string]string { return loadClaimedDirs(c, dir) })
}

func BuildFile(c *config.Config, dir string) *rule.File {
	for _, name := range c.ValidBuildFileNames {
		if file, err := rule.LoadFile(filepath.Join(absPath(c, dir), name), dir); err == nil {
			return file
		}
	}
	return nil
}

func loadClaimedDirs(c *config.Config, dir string) map[string]string {
	file := BuildFile(c, dir)
	if file == nil {
		return nil
	}
	claimed := make(map[string]string)
	claimFor := func(owner, src string) {
		name, local := LocalSource(dir, src)
		if !local || path.IsAbs(name) {
			return
		}
		for parent := range Parents(path.Clean(name)) {
			owned := path.Join(dir, parent)
			if _, ok := claimed[owned]; !ok && parent != "" {
				claimed[owned] = owner
			}
		}
	}
	for _, src := range slices.Sorted(maps.Keys(exportedFiles(file))) {
		claimFor(src, src)
	}
	for _, r := range file.Rules {
		claim := func(src string) { claimFor(r.Name(), src) }
		for _, key := range r.AttrKeys() {
			build.Walk(r.Attr(key), func(x build.Expr, _ []build.Expr) {
				switch x := x.(type) {
				case *build.StringExpr:
					claim(x.Value)
				case *build.CallExpr:
					for _, src := range globbedByDir(file, x) {
						claim(src)
					}
				}
			})
		}
	}
	return claimed
}

type AncestorOwnedNotice struct {
	Package string `json:"package"`
	Rule    string `json:"rule"`
}

var (
	ancestorMu      sync.Mutex
	ancestorNotices []AncestorOwnedNotice
)

func NoticeAncestorOwned(rel, owner string) {
	ancestorMu.Lock()
	defer ancestorMu.Unlock()
	ancestorNotices = append(ancestorNotices, AncestorOwnedNotice{Package: rel, Rule: owner})
}

func TakeAncestorOwned() []AncestorOwnedNotice {
	ancestorMu.Lock()
	out := ancestorNotices
	ancestorNotices = nil
	ancestorMu.Unlock()
	if out == nil {
		out = []AncestorOwnedNotice{}
	}
	sort.Slice(out, func(i, j int) bool {
		if out[i].Package != out[j].Package {
			return out[i].Package < out[j].Package
		}
		return out[i].Rule < out[j].Rule
	})
	return slices.Compact(out)
}
