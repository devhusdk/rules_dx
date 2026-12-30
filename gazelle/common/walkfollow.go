package common

import (
	"errors"
	"io/fs"
	"os"
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
)

func WalkFollow(fsys fs.FS, root string, fn func(name string, dir bool) error) error {
	info, err := fs.Stat(fsys, root)
	if errors.Is(err, fs.ErrNotExist) {
		return nil
	}
	if err != nil {
		return err
	}
	if !info.IsDir() {
		return nil
	}
	return walkFollow(fsys, root, []fs.FileInfo{info}, fn)
}

func walkFollow(fsys fs.FS, dir string, open []fs.FileInfo, fn func(name string, dir bool) error) error {
	entries, err := fs.ReadDir(fsys, dir)
	if err != nil {
		return err
	}
	for _, e := range entries {
		name := path.Join(dir, e.Name())
		info, skip, followedErr := followedDir(fsys, name, e)
		if followedErr != nil {
			return followedErr
		}
		if skip {
			continue
		}
		if info == nil {
			if fnErr := fn(name, false); fnErr != nil {
				return fnErr
			}
			continue
		}
		if slices.ContainsFunc(open, func(o fs.FileInfo) bool { return os.SameFile(o, info) }) {
			continue
		}
		followedErr = fn(name, true)
		if errors.Is(followedErr, fs.SkipDir) {
			continue
		}
		if followedErr != nil {
			return followedErr
		}
		if walkErr := walkFollow(fsys, name, append(open, info), fn); walkErr != nil {
			return walkErr
		}
	}
	return nil
}

func followedDir(fsys fs.FS, name string, e fs.DirEntry) (info fs.FileInfo, skip bool, err error) {
	link := e.Type()&(fs.ModeSymlink|fs.ModeIrregular) != 0
	if !e.IsDir() && !link {
		return nil, !regular(e.Type()), nil
	}
	info, err = fs.Stat(fsys, name)
	if err != nil {
		if link {
			return nil, true, nil
		}
		return nil, false, err
	}
	if !info.IsDir() {
		return nil, !regular(info.Mode()), nil
	}
	if link && bazelConvenienceLink(fsys, name) {
		return nil, true, nil
	}
	return info, false, nil
}

func bazelConvenienceLink(fsys fs.FS, name string) bool {
	if !strings.HasPrefix(path.Base(name), "bazel-") {
		return false
	}
	target, err := fs.ReadLink(fsys, name)
	return err == nil && slices.Contains(strings.Split(filepath.ToSlash(target), "/"), "execroot")
}

type SourceTree struct {
	FS     fs.FS
	Config *config.Config
	Rel    string
	Hidden bool
}

func (t SourceTree) Files(dir string, keep func(name string) bool) ([]string, error) {
	return t.walk(dir, false, t.claimed, keep)
}

func (t SourceTree) Tree(dir string, keep func(name string) bool) ([]string, error) {
	return t.walk(dir, true, t.claimed, keep)
}

func (t SourceTree) TreeWithPackages(dir string, keep func(name string) bool) ([]string, error) {
	return t.walk(dir, true, t.excluded, keep)
}

func (t SourceTree) walk(dir string, nested bool, skipped func(string) bool, keep func(name string) bool) ([]string, error) {
	if _, err := fs.Stat(t.FS, dir); errors.Is(err, fs.ErrNotExist) || skipped(dir) {
		return nil, nil
	}
	var files []string
	err := WalkFollow(t.FS, dir, func(name string, isDir bool) error {
		if !isDir {
			if keep(name) && !t.excluded(name) {
				files = append(files, name)
			}
			return nil
		}
		if !nested || !t.Hidden && strings.HasPrefix(path.Base(name), ".") || skipped(name) {
			return fs.SkipDir
		}
		return nil
	})
	return files, err
}

func (t SourceTree) claimed(name string) bool {
	return t.excluded(name) || HasBuildFile(t.Config, path.Join(t.Rel, name))
}

func (t SourceTree) excluded(name string) bool {
	return Excluded(t.Config, path.Join(t.Rel, name))
}

func OwnedByAncestor(c *config.Config, rel string, treeDirs ...string) bool {
	for dir := rel; dir != "" && dir != "." && !HasBuildFile(c, dir); dir = path.Dir(dir) {
		if slices.Contains(treeDirs, path.Base(dir)) {
			return true
		}
	}
	return false
}

const excludesKey = "dx_excludes"

type excludeConfig struct {
	rel      string
	patterns []excludePattern
}

type excludePattern struct {
	line     *DirectiveLine
	segments [][]string
}

func ConfigureExcludes(c *config.Config, rel string, f *rule.File) {
	inherited, configured := c.Exts[excludesKey].(excludeConfig)
	if configured && inherited.rel == rel {
		return
	}
	patterns := slices.Clip(inherited.patterns)
	for _, line := range configureDirectives(c, rel, f).lines {
		if d := line.Directive; d.Key == "exclude" {
			patterns = append(patterns, excludePattern{line, globSegments(path.Join(rel, d.Value) + "/**")})
		}
	}
	c.Exts[excludesKey] = excludeConfig{rel: rel, patterns: patterns}
}

func Excluded(c *config.Config, name string) bool {
	if c == nil {
		return false
	}
	excludes := As[excludeConfig](c.Exts[excludesKey])
	for _, exclude := range excludes.patterns {
		if matchesSegments(exclude.segments, name) {
			exclude.line.MarkUsed()
			return true
		}
	}
	return leftOutByCompiler(c, name)
}

func excludedBelow(c *config.Config, dir string) func(name string) bool {
	var declared [][][]string
	for ancestor := range Ancestors(dir) {
		file := BuildFile(c, ancestor)
		if file == nil {
			continue
		}
		for _, d := range file.Directives {
			if d.Key == "exclude" {
				declared = append(declared, globSegments(path.Join(ancestor, d.Value)+"/**"))
			}
		}
	}
	return func(name string) bool {
		return Excluded(c, name) || slices.ContainsFunc(declared, func(pattern [][]string) bool { return matchesSegments(pattern, name) })
	}
}

func expandBraces(pattern string) []string {
	open := strings.IndexByte(pattern, '{')
	if open < 0 {
		return []string{pattern}
	}
	depth, start := 0, open+1
	var options []string
	for i := open; i < len(pattern); i++ {
		switch c := pattern[i]; {
		case c == '{':
			depth++
		case c == ',' && depth == 1:
			options = append(options, pattern[start:i])
			start = i + 1
		case c == '}':
			if depth--; depth > 0 {
				continue
			}
			var out []string
			for _, option := range append(options, pattern[start:i]) {
				out = append(out, expandBraces(pattern[:open]+option+pattern[i+1:])...)
			}
			return out
		}
	}
	return []string{pattern}
}

func globSegments(pattern string) [][]string {
	expanded := expandBraces(pattern)
	out := make([][]string, len(expanded))
	for i, p := range expanded {
		out[i] = strings.Split(p, "/")
	}
	return out
}

func MatchGlob(pattern, name string) bool {
	return matchesSegments(globSegments(pattern), name)
}

func matchesSegments(patterns [][]string, name string) bool {
	segments := strings.Split(name, "/")
	return slices.ContainsFunc(patterns, func(p []string) bool { return matchSegments(p, segments) })
}

func matchSegments(pat, segs []string) bool {
	if len(pat) == 0 {
		return len(segs) == 0
	}
	if pat[0] == "**" {
		for i := 0; i <= len(segs); i++ {
			if matchSegments(pat[1:], segs[i:]) {
				return true
			}
		}
		return false
	}
	if len(segs) == 0 {
		return false
	}
	if ok, err := path.Match(pat[0], segs[0]); err != nil || !ok {
		return false
	}
	return matchSegments(pat[1:], segs[1:])
}
