package common

import (
	"io/fs"
	"path"
	"slices"
	"strings"

	"github.com/bazelbuild/bazel-gazelle/config"
)

type gitIgnoreLine struct {
	segments []string
	folder   bool
	negated  bool
}

func parseGitIgnore(content []byte) []gitIgnoreLine {
	var lines []gitIgnoreLine
	for text := range strings.SplitSeq(string(StripBOM(content)), "\n") {
		text = trimGitIgnore(strings.TrimSuffix(text, "\r"))
		if text == "" || strings.HasPrefix(text, "#") {
			continue
		}
		var line gitIgnoreLine
		text, line.negated = strings.CutPrefix(text, "!")
		text, line.folder = strings.CutSuffix(text, "/")
		anchored := strings.Contains(text, "/")
		text = strings.TrimPrefix(text, "/")
		if text == "" {
			continue
		}
		line.segments = strings.Split(strings.ReplaceAll(text, "[!", "[^"), "/")
		if !anchored {
			line.segments = append([]string{"**"}, line.segments...)
		}
		if last := len(line.segments) - 1; line.segments[last] == "**" {
			line.segments = append(line.segments, "*")
		}
		lines = append(lines, line)
	}
	return lines
}

func trimGitIgnore(text string) string {
	for strings.HasSuffix(text, " ") && !strings.HasSuffix(text, `\ `) {
		text = strings.TrimSuffix(text, " ")
	}
	return text
}

func (l gitIgnoreLine) matches(name string, dir bool) bool {
	return (dir || !l.folder) && matchSegments(l.segments, strings.Split(name, "/"))
}

func GitIgnored(c *config.Config, rel string, dir bool, languageName string, fail FailFunc) bool {
	return ignoreMatched(c, rel, dir, languageName, fail) && !trackedByGit(c, languageName, fail).has(rel, dir)
}

func ignoreMatched(c *config.Config, rel string, dir bool, languageName string, fail FailFunc) bool {
	if rel == "" {
		return false
	}
	return Cached(c, "gitignored", rel, func() bool {
		parent := path.Dir(rel)
		if parent == "." {
			parent = ""
		}
		if ignoreMatched(c, parent, true, languageName, fail) {
			return true
		}
		for from := range Ancestors(parent) {
			name := strings.TrimPrefix(strings.TrimPrefix(rel, from), "/")
			for _, line := range slices.Backward(gitIgnoreLines(c, from, languageName, fail)) {
				if line.matches(name, dir) {
					return !line.negated
				}
			}
		}
		return false
	})
}

func GitIgnoredFolder(c *config.Config, rel, languageName string, fail FailFunc) bool {
	if rel == "" {
		return false
	}
	if GitIgnored(c, rel, true, languageName, fail) {
		return true
	}
	entries, err := readDir(c, rel)
	return err == nil && len(entries) > 0 && !slices.ContainsFunc(entries, func(e fs.DirEntry) bool {
		return e.Name() != ".gitignore" && !GitIgnored(c, path.Join(rel, e.Name()), e.IsDir(), languageName, fail)
	})
}

func gitIgnoreLines(c *config.Config, dir, languageName string, fail FailFunc) []gitIgnoreLine {
	return Cached(c, "gitignore", dir, func() []gitIgnoreLine {
		content, _ := ReadReported(fail, languageName, absPath(c, dir), dir, ".gitignore")
		return parseGitIgnore(content)
	})
}
