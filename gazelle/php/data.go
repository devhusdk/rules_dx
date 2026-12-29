package php

import (
	"bytes"
	"path"
	"path/filepath"
	"slices"
	"strconv"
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
	dataKey  = "dx_php_data"
	dirConst = "__DIR__"

	ownershipLang = "ownership"
)

func kindInfo(extraMergeable ...string) rule.KindInfo {
	info := common.LibraryKindInfo(extraMergeable...)
	info.ResolveAttrs[dataAttr] = true
	return info
}

func pathsBesideCode(content []byte) []string {
	if !bytes.Contains(content, []byte(dirConst)) {
		return nil
	}
	tree := treesitter.Parse(grammar(), content)
	defer tree.Release()
	var paths []string
	var visit func(n *treesitter.Node, continued bool)
	visit = func(n *treesitter.Node, continued bool) {
		if left, right, joined := concatenation(tree, n); joined {
			if found, constant := constantPath(tree, n); !constant {
				visit(left, true)
				visit(right, false)
			} else if !continued {
				paths = append(paths, path.Clean(found))
			}
			return
		}
		for _, c := range n.Children() {
			visit(c, continued && tree.Type(n) == "parenthesized_expression")
		}
	}
	if tree.Root != nil {
		visit(tree.Root, false)
	}
	slices.Sort(paths)
	return slices.Compact(paths)
}

func concatenation(tree *treesitter.Tree, n *treesitter.Node) (left, right *treesitter.Node, ok bool) {
	kids := n.Children()
	if tree.Type(n) != "binary_expression" || tree.FirstChild(n, ".") == nil {
		return nil, nil, false
	}
	return kids[0], kids[len(kids)-1], true
}

func constantPath(tree *treesitter.Tree, n *treesitter.Node) (string, bool) {
	left, right, joined := concatenation(tree, n)
	if !joined {
		return constantFolder(tree, n)
	}
	folder, constant := constantPath(tree, left)
	text, literal := literalText(tree, right)
	_, _, begun := concatenation(tree, left)
	return folder + text, constant && literal && (begun || strings.HasPrefix(text, "/"))
}

func constantFolder(tree *treesitter.Tree, n *treesitter.Node) (string, bool) {
	switch tree.Type(n) {
	case "name":
		return ".", tree.Text(n) == dirConst
	case "parenthesized_expression":
		if kids := n.Children(); len(kids) == 3 {
			return constantPath(tree, kids[1])
		}
	case "function_call_expression":
		kids := n.Children()
		if len(kids) != 2 || !strings.EqualFold(strings.TrimPrefix(tree.Text(kids[0]), `\`), "dirname") {
			return "", false
		}
		var args []*treesitter.Node
		for _, c := range kids[1].Children() {
			if tree.Type(c) == "argument" && len(c.Children()) == 1 {
				args = append(args, c.Children()[0])
			}
		}
		levels := 1
		if len(args) == 2 {
			var err error
			if levels, err = strconv.Atoi(tree.Text(args[1])); err != nil {
				return "", false
			}
		}
		if len(args) == 0 || len(args) > 2 || levels < 1 {
			return "", false
		}
		folder, constant := constantFolder(tree, args[0])
		return folder + strings.Repeat("/..", levels), constant
	}
	return "", false
}

func literalText(tree *treesitter.Tree, n *treesitter.Node) (string, bool) {
	text := tree.Text(n)
	switch tree.Type(n) {
	case "string":
		return strings.Trim(text, "'"), !strings.Contains(text, `\`)
	case "encapsed_string":
		return strings.Trim(text, `"`), !strings.ContainsAny(text, `\$`)
	}
	return "", false
}

type dataPlan struct {
	entries  *common.Entries
	file     *rule.File
	reads    []string
	requires []string
}

func planData(args language.GenerateArgs, kinds map[string]rule.KindInfo, r *rule.Rule, sources []common.SourceFile, rep common.Reporter) {
	plan := dataPlan{entries: common.NewEntries(args, kinds), file: args.File}
	for _, source := range sources {
		for _, found := range pathsBesideCode(source.Content) {
			file := path.Join(args.Rel, path.Dir(source.Name), found)
			switch {
			case isSupported(file):
				plan.requires = append(plan.requires, file)
			case isData(args.Config, file, rep):
				plan.reads = append(plan.reads, file)
			}
		}
	}
	slices.Sort(plan.reads)
	plan.reads = slices.Compact(plan.reads)
	r.SetPrivateAttr(dataKey, plan)
}

func isData(c *config.Config, file string, rep common.Reporter) bool {
	return !strings.HasPrefix(file, "../") && !isSupported(file) && !hasDir(file, []string{"vendor"}) &&
		!strings.ContainsFunc(file, func(r rune) bool { return r == ':' || r == '\\' || r < ' ' || r == 0x7f }) &&
		common.IsFile(c, file) && !common.Excluded(c, file) && !common.GitIgnored(c, file, false, languageName, rep.Fail)
}

func planGeneratedData(args language.GenerateArgs, kinds map[string]rule.KindInfo, rules []*rule.Rule, rep common.Reporter) {
	for _, r := range rules {
		var sources []common.SourceFile
		for _, attr := range []string{"srcs", "autoload_files"} {
			for _, name := range common.LocalSources(args.File, r, attr) {
				if content, err := common.ReadSource(filepath.Join(args.Dir, filepath.FromSlash(name))); err == nil {
					sources = append(sources, common.SourceFile{Name: name, Content: content})
				}
			}
		}
		planData(args, kinds, r, sources, rep)
	}
}

func readToo(r *rule.Rule, files []string) {
	if plan, planned := r.PrivateAttr(dataKey).(dataPlan); planned {
		plan.reads = slices.Concat(plan.reads, files)
		slices.Sort(plan.reads)
		plan.reads = slices.Compact(plan.reads)
		r.SetPrivateAttr(dataKey, plan)
	}
}

func resolveData(c *config.Config, ix *resolve.RuleIndex, r *rule.Rule, from label.Label) {
	plan, planned := r.PrivateAttr(dataKey).(dataPlan)
	if !planned {
		return
	}
	var data []string
	for _, file := range plan.reads {
		pkg, name := packageOf(c, file, from.Pkg)
		if pkg == from.Pkg {
			data = append(data, name)
			continue
		}
		if plan.lists(c, r, from, pkg, name) {
			continue
		}
		holders := ix.FindRulesByImportWithConfig(c, resolve.ImportSpec{Lang: ownershipLang, Imp: file}, ownershipLang)
		if len(holders) == 0 {
			common.NoticeSkippedFile(file, "is not in the data of "+label.New("", from.Pkg, from.Name).String()+", which reads it: it is in another package; add a target that lists it to data")
			continue
		}
		data = append(data, holders[0].Label.Rel(from.Repo, from.Pkg).String())
	}
	slices.Sort(data)
	plan.entries.Set(r, dataAttr, slices.Compact(data), func(entry string, kind common.EntryKind) bool {
		name, local := common.LocalSource(from.Pkg, entry)
		if kind != common.FileEntry || !local {
			return kind == common.MissingEntry
		}
		pkg, _ := packageOf(c, path.Join(from.Pkg, name), from.Pkg)
		return pkg != from.Pkg
	})
}

func packageOf(c *config.Config, file, from string) (pkg, name string) {
	for dir := range common.Parents(file) {
		if dir == from || common.IsPackage(c, dir) {
			return dir, strings.TrimPrefix(strings.TrimPrefix(file, dir), "/")
		}
	}
	return "", file
}

func (p dataPlan) lists(c *config.Config, r *rule.Rule, from label.Label, pkg, name string) bool {
	existing := p.entries.Existing(r)
	if existing == nil {
		return false
	}
	build := common.BuildFile(c, pkg)
	return slices.ContainsFunc(common.ExprSources(p.file, existing.Attr(dataAttr)), func(entry string) bool {
		target := common.CanonicalLabel(from, entry)
		if target.Repo != "" || target.Pkg != pkg {
			return false
		}
		return target.Name == name || build != nil && slices.ContainsFunc(build.Rules, func(holder *rule.Rule) bool {
			return holder.Name() == target.Name && slices.Contains(common.LocalSources(build, holder, "srcs"), name)
		})
	})
}
