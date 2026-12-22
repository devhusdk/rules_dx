package common

import (
	"fmt"
	"path"
	"path/filepath"
	"slices"
	"sort"
	"strings"
	"sync"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/buildtools/build"
)

func AncestorOwner(c *config.Config, rel string) (string, bool) {
	for dir := path.Dir(rel); rel != "" && rel != "."; dir = path.Dir(dir) {
		if dir == "." {
			dir = ""
		}
		for _, claim := range pathClaims(c, dir) {
			if strings.HasPrefix(claim.path, rel+"/") {
				return fmt.Sprintf("//%s:%s", dir, claim.rule), true
			}
		}
		if dir == "" {
			break
		}
	}
	return "", false
}

type pathClaim struct {
	path string
	rule string
}

func pathClaims(c *config.Config, dir string) []pathClaim {
	d, ok := c.Exts[dirCacheKey].(*dirCache)
	if !ok {
		return loadPathClaims(c, dir)
	}
	d.mu.Lock()
	defer d.mu.Unlock()
	claims, ok := d.claims[dir]
	if !ok {
		claims = loadPathClaims(c, dir)
		d.claims[dir] = claims
	}
	return claims
}

func loadPathClaims(c *config.Config, dir string) []pathClaim {
	for _, name := range c.ValidBuildFileNames {
		file, err := rule.LoadFile(filepath.Join(absPath(c, dir), name), dir)
		if err != nil {
			continue
		}
		var claims []pathClaim
		for _, r := range file.Rules {
			for _, key := range r.AttrKeys() {
				build.Walk(r.Attr(key), func(x build.Expr, _ []build.Expr) {
					if str, ok := x.(*build.StringExpr); ok && strings.Contains(str.Value, "/") {
						claims = append(claims, pathClaim{path: path.Join(dir, str.Value), rule: r.Name()})
					}
				})
			}
		}
		return claims
	}
	return nil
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
