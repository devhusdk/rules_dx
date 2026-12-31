package cc

import (
	"bytes"
	"fmt"
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"

	"github.com/devhusdk/rules_dx/gazelle/common"
)

const (
	includedSuffix = ".included"
	includedKind   = "filegroup"
)

func includedLabel(target string) string {
	return "//" + strings.TrimPrefix(path.Dir(target), ".") + ":" + path.Base(target) + includedSuffix
}

func includedIndex(c *config.Config, pkg string) map[string][]string {
	return common.Cached(c, "cc included sources", "", func() map[string][]string {
		found := make(map[string][]string)
		parsed := lexCache{}
		fail := func(ref common.PackageRef, format string, args ...any) {
			common.Errors.Add(common.GenerationError{Language: languageName, Package: ref, Message: fmt.Sprintf(format, args...)})
		}
		err := common.WalkSources(c, languageName, fail, func(rel string) error {
			if !IsSource(rel) && !isTextual(rel) {
				return nil
			}
			content, err := common.ReadSource(filepath.Join(c.RepoRoot, filepath.FromSlash(rel)))
			if err != nil {
				common.ReportUnread(languageName, strings.TrimPrefix(path.Dir(rel), "."), path.Base(rel), err)
				return nil
			}
			if !bytes.Contains(content, []byte("../")) {
				return nil
			}
			for _, include := range parsed.get(content).quoted {
				target := path.Join(path.Dir(rel), include)
				if !strings.HasPrefix(include, "../") || !IsSource(target) || strings.HasPrefix(target, "../") || !common.IsFile(c, target) {
					continue
				}
				dir := path.Join(path.Dir(target), ".")
				if dir == "." {
					dir = ""
				}
				if name := path.Base(target); !slices.Contains(found[dir], name) {
					found[dir] = append(found[dir], name)
				}
			}
			return nil
		})
		if err != nil {
			common.ReportUnread(languageName, pkg, ".", err)
		}
		for _, names := range found {
			slices.Sort(names)
		}
		return found
	})
}

func exportIncluded(args language.GenerateArgs, result *language.GenerateResult) {
	wanted := make(map[string]bool)
	for _, file := range includedIndex(args.Config, args.Rel)[args.Rel] {
		name := file + includedSuffix
		wanted[name] = true
		if common.ExistingRule(args.File, includedKind, name) != nil {
			continue
		}
		r := rule.NewRule(includedKind, name)
		r.SetAttr("srcs", []string{file})
		r.SetAttr("visibility", []string{"//visibility:public"})
		result.Gen = append(result.Gen, r)
		result.Imports = append(result.Imports, nil)
	}
	if args.File == nil {
		return
	}
	for _, old := range args.File.Rules {
		if old.Kind() != includedKind || !strings.HasSuffix(old.Name(), includedSuffix) || wanted[old.Name()] || old.ShouldKeep() {
			continue
		}
		old.DelAttr("srcs")
		result.Empty = append(result.Empty, rule.NewRule(includedKind, old.Name()))
	}
}
