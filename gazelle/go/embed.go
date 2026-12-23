package golang

import (
	"fmt"
	"go/scanner"
	"go/token"
	"io/fs"
	"os"
	"path"
	"slices"
	"strconv"
	"strings"
	"unicode"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/devhusdk/rules_dx/gazelle/common"
	"golang.org/x/mod/module"
)

const embedDirective = "//go:embed"

func embedPatterns(content []byte) ([]string, error) {
	fset := token.NewFileSet()
	var s scanner.Scanner
	s.Init(fset.AddFile("source.go", -1, len(content)), content, nil, scanner.ScanComments)
	var patterns []string
	for {
		pos, tok, text := s.Scan()
		if tok == token.EOF {
			return patterns, nil
		}
		args, ok := strings.CutPrefix(text, embedDirective)
		if tok != token.COMMENT || !ok {
			continue
		}
		for args = strings.TrimSpace(args); args != ""; args = strings.TrimSpace(args) {
			end := strings.IndexFunc(args, unicode.IsSpace)
			if end < 0 {
				end = len(args)
			}
			pattern := args[:end]
			if args[0] == '"' || args[0] == '`' {
				quoted, err := strconv.QuotedPrefix(args)
				if err != nil {
					return nil, fmt.Errorf("line %d: invalid quoted string in %s", fset.Position(pos).Line, text)
				}
				if pattern, err = strconv.Unquote(quoted); err != nil {
					return nil, fmt.Errorf("line %d: invalid quoted string in %s", fset.Position(pos).Line, text)
				}
				end = len(quoted)
			}
			patterns = append(patterns, pattern)
			args = args[end:]
		}
	}
}

type embedPattern struct {
	segments []string
	hidden   bool
}

func parseEmbedPattern(pattern string) embedPattern {
	glob, all := strings.CutPrefix(pattern, "all:")
	return embedPattern{segments: strings.Split(glob, "/"), hidden: all}
}

func (p embedPattern) covers(name string, dir bool) bool {
	segments := strings.Split(name, "/")
	for i, segment := range segments {
		if i < len(p.segments) {
			if ok, err := path.Match(p.segments[i], segment); err != nil || !ok {
				return false
			}
		} else if !p.hidden && ignoredByGo(segment) {
			return false
		}
	}
	return dir || len(segments) >= len(p.segments)
}

func ignoredByGo(name string) bool {
	return strings.HasPrefix(name, ".") || strings.HasPrefix(name, "_")
}

func embeddable(name string) bool {
	return module.CheckFilePath(name) == nil && !slices.Contains([]string{".bzr", ".hg", ".git", ".svn"}, name)
}

func embedSources(args language.GenerateArgs, files map[string]File, srcs []string) ([]string, error) {
	var patterns []embedPattern
	for _, src := range srcs {
		for _, pattern := range files[src].Embeds {
			patterns = append(patterns, parseEmbedPattern(pattern))
		}
	}
	if len(patterns) == 0 {
		return nil, nil
	}
	covered := func(name string, dir bool) bool {
		return embeddable(path.Base(name)) && slices.ContainsFunc(patterns, func(p embedPattern) bool { return p.covers(name, dir) })
	}
	out := slices.DeleteFunc(slices.Clone(args.GenFiles), func(name string) bool { return !covered(name, false) })
	err := common.WalkFollow(os.DirFS(args.Dir), ".", func(name string, dir bool) error {
		if !dir {
			if covered(name, false) && !slices.Contains(args.Config.ValidBuildFileNames, name) {
				out = append(out, name)
			}
			return nil
		}
		rel := path.Join(args.Rel, name)
		if !covered(name, true) || common.HasBuildFile(args.Config, rel) || common.IsFile(args.Config, path.Join(rel, goManifestFile)) {
			return fs.SkipDir
		}
		return nil
	})
	slices.Sort(out)
	return slices.Compact(out), err
}

func setEmbedSources(args language.GenerateArgs, r *rule.Rule, files map[string]File, srcs []string) error {
	found, err := embedSources(args, files, srcs)
	if err != nil {
		return err
	}
	entries := common.NewEntries(args, goKinds)
	old := entries.Existing(r)
	readAll := old != nil && entries.OnlyReads(old, "srcs", srcs)
	entries.Set(r, "embedsrcs", found, func(entry string, kind common.EntryKind) bool {
		return kind == common.MissingEntry || readAll && common.IsFile(args.Config, path.Join(args.Rel, entry))
	})
	return nil
}
