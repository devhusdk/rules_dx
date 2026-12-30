package ruby

import (
	"bytes"
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/treesitter"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/resolve"
)

const (
	dataAttr = "data"
	dataKey  = "dx_ruby_data"
)

func kindInfo(extraMergeable ...string) rule.KindInfo {
	info := common.LibraryKindInfo(extraMergeable...)
	info.ResolveAttrs[dataAttr] = true
	return info
}

func pathsBesideCode(content []byte) []string {
	if !bytes.Contains(content, []byte("__dir__")) && !bytes.Contains(content, []byte("__FILE__")) {
		return nil
	}
	tree := treesitter.Parse(grammar(), content)
	defer tree.Release()
	var paths []string
	tree.Walk(tree.Root, func(n *treesitter.Node) bool {
		switch tree.Type(n) {
		case "call", "method_call", "string":
			value, anchored := pathValue(tree, n)
			if anchored && path.Ext(value) != ".rb" && !strings.Contains(value, thisFile) && !strings.ContainsAny(value, "*?") {
				paths = append(paths, value)
			}
		}
		return true
	})
	return paths
}

type dataPlan struct {
	entries *common.Entries
	outside []string
}

func ownsData(entry string, kind common.EntryKind) bool {
	return kind == common.MissingEntry || common.IsTestDataLabel(entry)
}

func planData(args language.GenerateArgs, kinds map[string]rule.KindInfo, r *rule.Rule, rep common.Reporter) {
	srcs := r.AttrStrings("srcs")
	data := r.AttrStrings(dataAttr)
	var local, outside []string
	for _, src := range srcs {
		content, err := common.ReadSource(filepath.Join(args.Dir, filepath.FromSlash(src)))
		if err != nil {
			continue
		}
		for _, found := range pathsBesideCode(content) {
			file := path.Join(args.Rel, path.Dir(src), found)
			if isSupported(file) || !common.IsReadableData(args.Config, file, languageName, rep.Fail) {
				continue
			}
			if pkg, name := common.PackageOf(args.Config, file, args.Rel); pkg != args.Rel {
				outside = append(outside, file)
			} else if !slices.Contains(srcs, name) {
				local = append(local, name)
			}
		}
	}
	entries := common.NewEntries(args, kinds)
	slices.Sort(local)
	entries.Set(r, dataAttr, slices.Compact(slices.Concat(data, local)), ownsData)
	slices.Sort(outside)
	r.SetPrivateAttr(dataKey, dataPlan{entries: entries, outside: slices.Compact(outside)})
}

func resolveData(c *config.Config, ix *resolve.RuleIndex, r *rule.Rule, from label.Label) {
	plan, planned := r.PrivateAttr(dataKey).(dataPlan)
	if !planned {
		return
	}
	data := r.AttrStrings(dataAttr)
	for _, file := range plan.outside {
		if holder, held := common.HolderLabel(c, ix, file, from); held && !slices.Contains(data, holder) {
			data = append(data, holder)
		}
	}
	plan.entries.Set(r, dataAttr, data, ownsData)
}
