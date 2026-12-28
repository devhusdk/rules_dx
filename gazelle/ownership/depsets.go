package ownership

import (
	"encoding/json"
	"os"
	"path"
	"sort"
	"strings"
	"sync"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
)

const dependencySetKind = "dx_dependency_set"

type dependencySet struct {
	Dir  string `json:"dir"`
	Name string `json:"name"`
}

type dependencySetsEnv struct {
	sets     []dependencySet
	given    bool
	err      error
	reported bool
}

var (
	dependencySetsOnce sync.Once
	dependencySetsRead dependencySetsEnv
)

func readDependencySets() *dependencySetsEnv {
	dependencySetsOnce.Do(func() {
		raw, given := os.LookupEnv(common.EnvGenerateDependencySets)
		dependencySetsRead.given = given
		if given {
			dependencySetsRead.err = json.Unmarshal([]byte(raw), &dependencySetsRead.sets)
		}
	})
	return &dependencySetsRead
}

func cleanDir(dir string) string {
	if dir = path.Clean(dir); dir == "." {
		return ""
	}
	return dir
}

func owningPackage(c *config.Config, dir string) (string, bool) {
	for dir := range common.Ancestors(dir) {
		if common.HasBuildFile(c, dir) {
			return dir, true
		}
	}
	return "", false
}

func dependencySetRules(args language.GenerateArgs, sets []dependencySet) []*rule.Rule {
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
		out = append(out, rule.NewRule(dependencySetKind, set.Name))
	}
	sort.Slice(out, func(i, j int) bool { return out[i].Name() < out[j].Name() })
	return out
}

func inPackageTree(rel, dir string) bool {
	return rel == "" || dir == rel || strings.HasPrefix(dir, rel+"/")
}

func dependencySets(args language.GenerateArgs, rep common.Reporter) ([]*rule.Rule, bool) {
	env := readDependencySets()
	if !env.given {
		return nil, false
	}
	if env.err != nil {
		if !env.reported {
			env.reported = true
			rep.Fail(common.InPackage(args.Rel), "%s: malformed %s: %v", languageName, common.EnvGenerateDependencySets, env.err)
		}
		return nil, false
	}
	return dependencySetRules(args, env.sets), true
}

func dependencySetStale(existing *rule.Rule, authoritative bool) bool {
	return authoritative && existing.Kind() == dependencySetKind
}
