package common

import (
	"errors"
	"path"
	"strings"

	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/buildtools/build"
)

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
	return strings.HasPrefix(slash, "paket.") && strings.HasSuffix(slash, ".bzl") ||
		strings.HasSuffix(slash, ".lock") ||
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
	data, _ = ReadReported(fail, languageName, c.RepoRoot, "", "REPO.bazel")
	patterns, err := ignorePatterns(data)
	if err != nil {
		FailRead(fail, languageName, "", "REPO.bazel", err)
	}
	ignored.patterns = patterns
	return ignored
}

func ignorePatterns(data []byte) ([]string, error) {
	file, err := build.ParseDefault("REPO.bazel", data)
	if err != nil {
		return nil, err
	}
	var patterns []string
	for _, stmt := range file.Stmt {
		call, isCall := stmt.(*build.CallExpr)
		if !isCall {
			continue
		}
		if name, isName := call.X.(*build.Ident); !isName || name.Name != "ignore_directories" {
			continue
		}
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

func MatchesAnyGlob(patterns []string, target string) bool {
	for _, pattern := range patterns {
		if MatchGlob(pattern, target) {
			return true
		}
	}
	return false
}
