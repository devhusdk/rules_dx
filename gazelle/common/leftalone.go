package common

import (
	"errors"
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/buildtools/build"
)

const repoFile = "REPO.bazel"

var errComputedIgnore = errors.New("ignore_directories needs one list of string literals")

func moduleLockAttrs() map[string]bool {
	attrs := map[string]bool{cargoLockAttr: true, npmLockTag.Lock: true}
	for _, parser := range externalParsers {
		if tag := parser.Tag; tag != nil && parser.Discover == LockName(tag.Ecosystem) {
			attrs[tag.Lock] = true
		}
	}
	return attrs
}

func LeftAlone(slash string) bool {
	return strings.HasSuffix(slash, ".lock") ||
		strings.Contains(path.Base(slash), ".local.")
}

func ModuleLocks(c *config.Config) map[string]bool {
	return Cached(c, "module_locks", "", func() map[string]bool {
		locks := make(map[string]bool)
		if !Exists(c, "MODULE.bazel") {
			return locks
		}
		attrs := moduleLockAttrs()
		for _, tag := range ModuleTags(c.RepoRoot) {
			for attr := range attrs {
				value, read := tag.String(attr)
				if file, local := tag.LocalFile(value); read == TagStringRead && local {
					locks[path.Clean(file)] = true
				}
			}
		}
		return locks
	})
}

func PackagesOfModuleFiles(c *config.Config) map[string]bool {
	return Cached(c, "packages_of_module_files", "", func() map[string]bool {
		packages := make(map[string]bool)
		if !Exists(c, "MODULE.bazel") {
			return packages
		}
		for _, tag := range ModuleTags(c.RepoRoot) {
			for _, label := range tag.localLabels() {
				_, pkg, name := splitLabel(label)
				if IsFile(c, path.Join(pkg, name)) {
					packages[pkg] = true
				}
			}
		}
		return packages
	})
}

type IgnoredDirs struct {
	paths    map[string]bool
	patterns []string
}

func (i *IgnoredDirs) Has(dir string) bool {
	return i.paths[dir] || MatchesAnyGlob(i.patterns, dir)
}

func BazelIgnored(c *config.Config, languageName string, fail FailFunc) *IgnoredDirs {
	ignored := &IgnoredDirs{paths: map[string]bool{}}
	data, _ := ReadReported(fail, languageName, c.RepoRoot, "", ".bazelignore")
	for line := range strings.SplitSeq(string(data), "\n") {
		line = strings.TrimSpace(line)
		if line != "" && !strings.HasPrefix(line, "#") {
			ignored.paths[path.Clean(line)] = true
		}
	}
	data, _ = ReadReported(fail, languageName, c.RepoRoot, "", repoFile)
	patterns, err := ignorePatterns(data)
	if err != nil {
		FailRead(fail, languageName, "", repoFile, err)
	}
	ignored.patterns = patterns
	return ignored
}

func ignorePatterns(data []byte) ([]string, error) {
	calls, err := repoFileCalls(data, "ignore_directories")
	if err != nil {
		return nil, err
	}
	var patterns []string
	for _, call := range calls {
		if len(call.List) != 1 {
			return nil, errComputedIgnore
		}
		list, isList := call.List[0].(*build.ListExpr)
		if !isList {
			return nil, errComputedIgnore
		}
		for _, item := range list.List {
			pattern, isString := item.(*build.StringExpr)
			if !isString {
				return nil, errComputedIgnore
			}
			patterns = append(patterns, pattern.Value)
		}
	}
	return patterns, nil
}

func repoFileCalls(data []byte, function string) ([]*build.CallExpr, error) {
	file, err := build.ParseDefault(repoFile, data)
	if err != nil {
		return nil, err
	}
	var calls []*build.CallExpr
	for _, stmt := range file.Stmt {
		call, isCall := stmt.(*build.CallExpr)
		if !isCall {
			continue
		}
		if name, isName := call.X.(*build.Ident); isName && name.Name == function {
			calls = append(calls, call)
		}
	}
	return calls, nil
}

// Why: BazelIgnored reports a REPO.bazel that cannot be read, so the error is not reported twice.
func repoDefaultVisibility(c *config.Config) bool {
	return Cached(c, "repo_default_visibility", "", func() bool {
		data, err := ReadOptional(filepath.Join(c.RepoRoot, repoFile))
		if err != nil {
			return false
		}
		calls, err := repoFileCalls(data, "repo")
		return err == nil && slices.ContainsFunc(calls, func(call *build.CallExpr) bool {
			return slices.ContainsFunc(call.List, func(arg build.Expr) bool {
				assign, named := arg.(*build.AssignExpr)
				if !named {
					return false
				}
				name, isName := assign.LHS.(*build.Ident)
				return isName && name.Name == "default_visibility"
			})
		})
	})
}

func MatchesAnyGlob(patterns []string, target string) bool {
	for _, pattern := range patterns {
		if MatchGlob(pattern, target) {
			return true
		}
	}
	return false
}
