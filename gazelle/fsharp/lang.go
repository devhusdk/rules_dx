package fsharp

import (
	"fmt"
	"slices"
	"sort"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
	bzl "github.com/bazelbuild/buildtools/build"
)

const languageName = "fsharp"

var SupportedExts = []string{".fs", ".fsi"}

const LibraryKind = "fsharp_library"

const BinaryKind = "fsharp_binary"

const TestKind = "fsharp_test"

var projects = common.NewProjectFolders(".fsproj", SupportedExts, []string{"bin", "obj"})

func TestTargetName(src string) (string, error) {
	return common.SnakeName(strings.ReplaceAll(src, "/", "_"), SupportedExts)
}

func NewLanguage() language.Language {
	return common.NewClassLang(common.ClassLangSpec{
		LanguageName:   languageName,
		LibraryKind:    LibraryKind,
		MainRule:       BinaryKind,
		Binaries:       &common.BinarySpec{Clashes: strings.EqualFold},
		Friends:        true,
		SharedNames:    true,
		MixedPackages:  true,
		DefsPackage:    "@rules_dx//fsharp:defs.bzl",
		UnresolvedHint: "add a local one-source library or an exact # gazelle:resolve mapping",
		Exts:           SupportedExts,
		TestNames:      common.TestNames{Suffixes: []string{"Test", "Tests"}},
		ClassIDs:       true,
		PackageIDs:     true,
		Candidates:     namespaceCandidates,
		Parse:          Parse,
		ParsesAhead:    true,
		IsStdLib:       IsStdLib,
		External:       "nuget",
		Tests:          &common.TestSpec{Kind: TestKind, Name: TestTargetName},
		Dotnet:         true,
		Mask:           common.MaskFSharpStyle,
		Runtime:        "FSharp.Core",
		Projects:       projects,
		OrderSrcs: func(_ string, sources []string, contents map[string][]byte, parsed map[string]common.ParsedSource) ([]string, error) {
			ordered, err := orderSourcesByDependency(sources, contents, parsed)
			slices.SortStableFunc(ordered, func(a, b string) int { return entryRank(parsed[a]) - entryRank(parsed[b]) })
			return ordered, err
		},
		MakeRule: func(name string, sources []string, _ []string) *rule.Rule {
			r := rule.NewRule(LibraryKind, name)
			r.SetSortedAttrs([]string{"deps"})
			r.SetAttr("srcs", newCompileOrder(sources))
			if comments := r.AttrComments("srcs"); comments != nil {
				comments.Before = append(comments.Before, bzl.Comment{Token: common.CompileOrderComment})
			}
			return r
		},
	})
}

func entryRank(source common.ParsedSource) int {
	if source.Main {
		return 1
	}
	return 0
}

func init() {
	common.RegisterLanguage(NewLanguage)
	common.RegisterProjectFolders(projects)
}

type compileOrder struct {
	list    *bzl.ListExpr
	ordered int
}

func newCompileOrder(sources []string) compileOrder {
	return compileOrder{list: common.MustAs[*bzl.ListExpr](rule.ExprFromValue(sources)), ordered: len(sources)}
}

func (o compileOrder) BzlExpr() bzl.Expr { return o.list }

func (o compileOrder) Merge(other bzl.Expr) bzl.Expr {
	old, ok := other.(*bzl.ListExpr)
	if !ok {
		return o.list
	}
	generated := make(map[string]int, len(o.list.List))
	for i, src := range o.list.List {
		generated[common.MustAs[*bzl.StringExpr](src).Value] = i
	}
	merged := slices.Clone(o.list.List[:o.ordered])
	next := 0
	for _, src := range old.List {
		i, listed := 0, false
		if s, sOK := src.(*bzl.StringExpr); sOK {
			i, listed = generated[s.Value]
		}
		if listed && i < o.ordered {
			if at := slices.Index(merged, o.list.List[i]); at >= 0 {
				merged[at] = src
				next = at + 1
			}
		} else if listed || rule.ShouldKeep(src) {
			merged = slices.Insert(merged, next, src)
			next++
		}
	}
	return &bzl.ListExpr{List: merged, ForceMultiLine: o.list.ForceMultiLine || old.ForceMultiLine}
}

type sourceNode struct {
	stem     string
	files    []string
	declared map[string]bool
	deps     map[*sourceNode]string
}

func (n *sourceNode) first() string { return n.files[0] }

func orderSourcesByDependency(sources []string, contents map[string][]byte, parsed map[string]common.ParsedSource) ([]string, error) {
	byStem := make(map[string]*sourceNode, len(sources))
	var nodes []*sourceNode
	owner := make(map[string]*sourceNode, len(sources))
	for _, src := range sources {
		stem := common.Stem(src, SupportedExts)
		n, ok := byStem[stem]
		if !ok {
			n = &sourceNode{stem: stem, declared: make(map[string]bool), deps: make(map[*sourceNode]string)}
			byStem[stem] = n
			nodes = append(nodes, n)
		}
		n.files = append(n.files, src)
	}
	for _, n := range nodes {
		sort.SliceStable(n.files, func(i, j int) bool {
			return strings.HasSuffix(n.files[i], ".fsi") && !strings.HasSuffix(n.files[j], ".fsi")
		})
		if last := n.files[len(n.files)-1]; strings.HasSuffix(last, ".fsi") {
			return nil, fmt.Errorf("%s has no implementation %s.fs", last, n.stem)
		}
	}
	declaredBy := make(map[string][]*sourceNode)
	for _, n := range nodes {
		id := common.ClassIdentity(n.first(), SupportedExts)
		for _, src := range n.files {
			names := ParseDeclaredNames(contents[src])
			if _, declared := parseTopDecl(maskedLines(contents[src])); !declared || slices.Contains(names, id) {
				n.declared[id] = true
				if _, taken := owner[id]; !taken {
					owner[id] = n
				}
			}
			for _, name := range names {
				if n.declared[name] {
					continue
				}
				n.declared[name] = true
				declaredBy[name] = append(declaredBy[name], n)
			}
		}
	}
	facts := make(map[string]sourceFacts, len(sources))
	for _, src := range sources {
		facts[src] = common.As[sourceFacts](parsed[src].Facts)
	}
	for _, n := range nodes {
		for _, src := range n.files {
			if full := facts[src].topModule(); strings.Contains(full, ".") {
				if _, taken := owner[full]; !taken {
					owner[full] = n
				}
				n.declared[full] = true
			}
		}
	}
	for name, decl := range declaredBy {
		if _, ok := owner[name]; !ok && len(decl) == 1 {
			owner[name] = decl[0]
		}
	}
	for _, n := range nodes {
		for _, src := range n.files {
			content, ok := contents[src]
			if !ok {
				continue
			}
			pkg := facts[src].pkg()
			names := ParseReferencedNames(content, pkg)
			for _, path := range facts[src].localOpens() {
				names = append(names, localOpenKeys(path, pkg)...)
			}
			sort.Strings(names)
			for _, name := range names {
				dep, depOK := owner[name]
				if !depOK || dep == n || n.declared[name] {
					continue
				}
				if _, seen := n.deps[dep]; !seen {
					n.deps[dep] = name
				}
			}
		}
	}
	sort.Slice(nodes, func(i, j int) bool { return nodes[i].first() < nodes[j].first() })
	emitted := make(map[*sourceNode]bool, len(nodes))
	ordered := make([]string, 0, len(sources))
	for len(ordered) < len(sources) {
		var next *sourceNode
		for _, n := range nodes {
			if emitted[n] {
				continue
			}
			blocked := false
			for dep := range n.deps {
				if !emitted[dep] {
					blocked = true
					break
				}
			}
			if !blocked {
				next = n
				break
			}
		}
		if next == nil {
			return nil, cycleError(nodes, emitted)
		}
		ordered = append(ordered, next.files...)
		emitted[next] = true
	}
	return ordered, nil
}

func cycleError(nodes []*sourceNode, emitted map[*sourceNode]bool) error {
	var cycle []string
	edge := ""
	for _, n := range nodes {
		if emitted[n] {
			continue
		}
		cycle = append(cycle, n.files...)
		if edge != "" {
			continue
		}
		var blockers []*sourceNode
		for dep := range n.deps {
			if !emitted[dep] {
				blockers = append(blockers, dep)
			}
		}
		sort.Slice(blockers, func(i, j int) bool { return blockers[i].first() < blockers[j].first() })
		dep := blockers[0]
		edge = fmt.Sprintf("%s -> %s (%s)", n.first(), dep.first(), n.deps[dep])
	}
	sort.Strings(cycle)
	return fmt.Errorf("cyclic F# compile order among %s, first edge %s; split the directory or order sources by hand", strings.Join(cycle, ", "), edge)
}
