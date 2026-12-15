package ownership

import (
	"encoding/json"
	"os"
	"path"
	"path/filepath"
	"sort"
	"strings"
	"sync"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
)

const (
	lockCheckKind   = "dx_lock_check"
	lockCheckSuffix = "_lock_check"
)

type lockSet struct {
	Dir       string `json:"dir"`
	Ecosystem string `json:"ecosystem"`
	Name      string `json:"name"`
}

type lockSetsEnv struct {
	sets     []lockSet
	given    bool
	err      error
	reported bool
}

var (
	lockSetsOnce sync.Once
	lockSetsRead lockSetsEnv
)

func readLockSets() *lockSetsEnv {
	lockSetsOnce.Do(func() {
		raw, given := os.LookupEnv(common.EnvGenerateLockSets)
		lockSetsRead.given = given
		if given {
			lockSetsRead.err = json.Unmarshal([]byte(raw), &lockSetsRead.sets)
		}
	})
	return &lockSetsRead
}

func lockCheckKindInfo() rule.KindInfo {
	return rule.KindInfo{
		NonEmptyAttrs:  map[string]bool{"ecosystem": true, "set": true},
		MergeableAttrs: map[string]bool{"dir": true, "ecosystem": true, "set": true},
	}
}

func cleanDir(dir string) string {
	if dir = path.Clean(dir); dir == "." {
		return ""
	}
	return dir
}

func hasBuildFile(c *config.Config, dir string) bool {
	for _, name := range c.ValidBuildFileNames {
		if info, err := os.Stat(filepath.Join(c.RepoRoot, filepath.FromSlash(dir), name)); err == nil && !info.IsDir() {
			return true
		}
	}
	return false
}

func owningPackage(c *config.Config, dir string) (string, bool) {
	for {
		if hasBuildFile(c, dir) {
			return dir, true
		}
		if dir == "" {
			return "", false
		}
		if dir = path.Dir(dir); dir == "." {
			dir = ""
		}
	}
}

func lockCheckRules(args language.GenerateArgs, sets []lockSet) []*rule.Rule {
	var out []*rule.Rule
	for _, set := range sets {
		dir := cleanDir(set.Dir)
		if !inPackageTree(args.Rel, dir) {
			continue
		}
		owner, ok := owningPackage(args.Config, dir)
		if !ok || owner != args.Rel {
			continue
		}
		r := rule.NewRule(lockCheckKind, set.Name+lockCheckSuffix)
		if rel := cleanDir(relativeTo(owner, dir)); rel != "" {
			r.SetAttr("dir", rel)
		}
		r.SetAttr("ecosystem", set.Ecosystem)
		r.SetAttr("set", set.Name)
		out = append(out, r)
	}
	sort.Slice(out, func(i, j int) bool { return out[i].Name() < out[j].Name() })
	return out
}

func inPackageTree(rel, dir string) bool {
	return rel == "" || dir == rel || strings.HasPrefix(dir, rel+"/")
}

func relativeTo(owner, dir string) string {
	if owner == "" || dir == owner {
		return strings.TrimPrefix(dir, owner)
	}
	return strings.TrimPrefix(dir, owner+"/")
}

func lockChecks(args language.GenerateArgs, rep common.Reporter) ([]*rule.Rule, bool) {
	env := readLockSets()
	if !env.given {
		return nil, false
	}
	if env.err != nil {
		if !env.reported {
			env.reported = true
			rep.Fail(common.InPackage(args.Rel), "%s: malformed %s: %v", languageName, common.EnvGenerateLockSets, env.err)
		}
		return nil, false
	}
	return lockCheckRules(args, env.sets), true
}

func lockCheckStale(existing *rule.Rule, authoritative bool) bool {
	return authoritative && existing.Kind() == lockCheckKind && existing.Name() == existing.AttrString("set")+lockCheckSuffix
}
