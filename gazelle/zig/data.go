package zig

import (
	"fmt"
	"path"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/buildtools/build"
)

const dataAttr = "data"

func (m moduleFiles) setTestData(args language.GenerateArgs, r *rule.Rule, main string, rep common.Reporter) {
	entries := common.NewEntries(args, zigKinds)
	existing := entries.Existing(r)
	var data []string
	for _, file := range m.named(args, main, rep) {
		if owningPackage(args, file) == args.Rel {
			data = append(data, strings.TrimPrefix(strings.TrimPrefix(file, args.Rel), "/"))
		} else if existing == nil || !mayList(args, existing.Attr(dataAttr), file) {
			common.NoticeSkippedFile(path.Join(args.Rel, main), fmt.Sprintf("names %q, which belongs to another package; if zig_test %q opens it, add its label to data", file, r.Name()))
		}
	}
	entries.Set(r, dataAttr, data, func(entry string, kind common.EntryKind) bool {
		name, local := common.LocalSource(args.Rel, entry)
		return kind == common.MissingEntry || kind == common.FileEntry && local && owningPackage(args, path.Join(args.Rel, name)) != args.Rel
	})
}

func (m moduleFiles) named(args language.GenerateArgs, main string, rep common.Reporter) []string {
	var files []string
	for source := range m.reach(main) {
		for _, text := range m[source].texts {
			file := path.Clean(text)
			if path.IsAbs(file) || file == "." || file == ".." || strings.HasPrefix(file, "../") || strings.HasPrefix(file, "@") || strings.ContainsAny(file, ":\\") {
				continue
			}
			found, err := common.FindFile(args.Config, file)
			if err != nil {
				common.FailRead(rep.Fail, languageName, args.Rel, file, err)
				continue
			}
			if found && !common.Excluded(args.Config, file) && !common.GitIgnored(args.Config, file, false, languageName, rep.Fail) {
				files = append(files, file)
			}
		}
	}
	slices.Sort(files)
	return slices.Compact(files)
}

func owningPackage(args language.GenerateArgs, file string) string {
	for dir := range common.Parents(file) {
		if dir == args.Rel || common.IsPackage(args.Config, dir) {
			return dir
		}
	}
	return ""
}

func mayList(args language.GenerateArgs, data build.Expr, file string) bool {
	if data == nil {
		return false
	}
	list, literal := data.(*build.ListExpr)
	return !literal || slices.ContainsFunc(list.List, func(item build.Expr) bool {
		entry, text := item.(*build.StringExpr)
		if !text {
			return true
		}
		target := common.CanonicalLabel(label.New(args.Config.RepoName, args.Rel, ""), entry.Value)
		return target.Repo == "" && target.Pkg != args.Rel && (target.Pkg == "" || strings.HasPrefix(file, target.Pkg+"/"))
	})
}
