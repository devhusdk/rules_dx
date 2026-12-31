package common

import (
	"slices"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	bzl "github.com/bazelbuild/buildtools/build"
)

func MissingPackage(c *config.Config, from label.Label, value string) bool {
	target := CanonicalLabel(from, value)
	if target.Repo != "" || target.Relative || target.Pkg == "" {
		return false
	}
	exists, folder, err := pathKind(c, target.Pkg)
	return err == nil && !(exists && folder)
}

func CanonicalLabel(from label.Label, value string) label.Label {
	target, err := label.Parse(value)
	if err != nil {
		return label.Label{Name: value, Relative: true}
	}
	return canonical(from, target)
}

func canonical(from, target label.Label) label.Label {
	if target.Repo == "@" || target.Repo == from.Repo && !target.Canonical {
		target.Repo, target.Canonical = "", false
	}
	return target.Abs("", from.Pkg)
}

func SiblingName(c *config.Config, pkg, value string) (string, bool) {
	target := CanonicalLabel(label.New(c.RepoName, pkg, ""), value)
	return target.Name, target == label.New("", pkg, target.Name)
}

func IsSiblingLabel(c *config.Config, pkg, value, name string) bool {
	sibling, ok := SiblingName(c, pkg, value)
	return ok && sibling == name
}

func UnionLabels(from label.Label, lists ...[]string) []string {
	seen := make(map[label.Label]bool)
	var out []string
	for _, value := range slices.Concat(lists...) {
		if target := CanonicalLabel(from, value); !seen[target] {
			seen[target] = true
			out = append(out, value)
		}
	}
	slices.Sort(out)
	return out
}

type WrittenLabels struct {
	from  label.Label
	items map[label.Label]*bzl.StringExpr
}

func NewWrittenLabels(from label.Label, items []*bzl.StringExpr) WrittenLabels {
	written := WrittenLabels{from: from, items: make(map[label.Label]*bzl.StringExpr, len(items))}
	for _, item := range items {
		target := CanonicalLabel(from, item.Value)
		if previous := written.items[target]; previous == nil || !rule.ShouldKeep(previous) && rule.ShouldKeep(item) {
			written.items[target] = item
		}
	}
	return written
}

func (w WrittenLabels) Has(value string) bool {
	return w.items[CanonicalLabel(w.from, value)] != nil
}

func (w WrittenLabels) Item(value string) *bzl.StringExpr {
	if item := w.items[CanonicalLabel(w.from, value)]; item != nil {
		return item
	}
	return &bzl.StringExpr{Value: value}
}

func ExprLabels(from label.Label, exprs ...bzl.Expr) map[label.Label]bool {
	labels := make(map[label.Label]bool)
	for _, expr := range exprs {
		for _, value := range ExprSources(nil, expr) {
			labels[CanonicalLabel(from, value)] = true
		}
	}
	return labels
}

func ListStrings(e bzl.Expr) []*bzl.StringExpr {
	var out []*bzl.StringExpr
	for _, part := range Addends(e) {
		if list, ok := part.(*bzl.ListExpr); ok {
			for _, item := range list.List {
				if str, strOK := item.(*bzl.StringExpr); strOK {
					out = append(out, str)
				}
			}
		}
	}
	return out
}
