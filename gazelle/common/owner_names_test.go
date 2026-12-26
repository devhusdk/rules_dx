package common

import (
	"maps"
	"slices"
	"testing"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
)

func TestOwnersNames(t *testing.T) {
	const (
		load = "load(\"@rules_dx//go:defs.bzl\", \"go_binary\", \"go_library\", \"go_test\")\n"
		loop = "[go_library(name = f, srcs = [f]) for f in [\"a.go\"]]\n"
	)
	both, second := []string{"a.go", "b.go"}, []string{"b.go"}
	for _, tc := range []struct {
		name, build         string
		names               []string
		unnamed             bool
		left, namedOrNobody []string
	}{
		{name: "nobody", left: both, namedOrNobody: both},
		{name: "another kind", build: `go_test(name = "t", srcs = ["a.go"])`, left: both, namedOrNobody: both},
		{name: "a genrule", build: `genrule(name = "g", srcs = ["a.go"], outs = ["x"], cmd = "")`, left: both, namedOrNobody: both},
		{name: "an exported file", build: `exports_files(["a.go"])`, left: both, namedOrNobody: both},
		{name: "two libraries", build: `go_library(name = "x", srcs = ["a.go"])
go_library(name = "y", srcs = ["a.go"])`, names: []string{"x", "y"}, left: second, namedOrNobody: both},
		{name: "the conventional library too", build: `go_library(name = "x", srcs = ["a.go"])
go_library(name = "pkg", srcs = ["a.go"])`, names: []string{"x", "pkg"}, left: both, namedOrNobody: both},
		{name: "an unreadable library", build: `go_library(name = "x", srcs = find())`},
		{name: "an unreadable library with the conventional name", build: `go_library(name = "pkg", srcs = find())`, left: both, namedOrNobody: both},
		{name: "a loop", build: loop, unnamed: true, left: second, namedOrNobody: second},
		{name: "a loop and the conventional library", build: loop + `go_library(name = "pkg", srcs = ["a.go"])`, names: []string{"pkg"}, unnamed: true, left: both, namedOrNobody: both},
	} {
		t.Run(tc.name, func(t *testing.T) {
			owners := FileOwners(ownerArgs(t, load+tc.build+"\n", nil), ownedKinds)
			if names, unnamed := owners.Names("a.go", "go_library"); !slices.Equal(names, tc.names) || unnamed != tc.unnamed {
				t.Errorf("names = %q, %t, want %q, %t", names, unnamed, tc.names, tc.unnamed)
			}
			if left := owners.Left(both, "go_library", "pkg"); !slices.Equal(left, tc.left) {
				t.Errorf("left = %q, want %q", left, tc.left)
			}
			if got := owners.WithoutHidden(both, "go_library", func(string) (string, error) { return "pkg", nil }); !slices.Equal(got, tc.namedOrNobody) {
				t.Errorf("without hidden = %q, want %q", got, tc.namedOrNobody)
			}
		})
	}
}

func TestOwnersAppTargets(t *testing.T) {
	const load = "load(\"@rules_dx//go:defs.bzl\", \"go_library\")\n"
	for _, tc := range []struct {
		name, build string
		want        []string
	}{
		{name: "none", want: []string{"pkg"}},
		{name: "every target of the application", build: `go_library(name = "x", srcs = ["a.go"], app_name = "app")
go_library(name = "y", app_name = "app")
go_library(name = "z", srcs = ["a.go", "b.go"], app_name = "other")`, want: []string{"x", "y"}},
		{name: "targets with all the sources", build: `go_library(name = "x", srcs = ["a.go", "b.go"])
go_library(name = "y", srcs = ["a.go", "b.go", "gone.go"])`, want: []string{"x", "y"}},
		{name: "a target with some of the sources", build: `go_library(name = "x", srcs = ["a.go"])`, want: []string{"pkg"}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			args := ownerArgs(t, load+tc.build+"\n", nil)
			got := FileOwners(args, ownedKinds).AppTargets(args.File, "go_library", "app", "pkg", []string{"a.go", "b.go"}, func(r *rule.Rule) string { return r.AttrString("app_name") })
			if !slices.Equal(got, tc.want) {
				t.Errorf("got %q, want %q", got, tc.want)
			}
		})
	}
}

func TestLibrarySplits(t *testing.T) {
	const load = "load(\"@rules_dx//go:defs.bzl\", \"go_library\")\n"
	for _, tc := range []struct {
		name, build string
		want        map[string][]string
	}{
		{name: "none", want: map[string][]string{"pkg": {"a.go", "b.go"}}},
		{name: "one library has every file", build: `go_library(name = "x", srcs = ["b.go", "a.go"])`, want: map[string][]string{"x": {"a.go", "b.go"}}},
		{name: "two libraries share a file", build: `go_library(name = "x", srcs = ["a.go"])
go_library(name = "y", srcs = ["a.go"])`, want: map[string][]string{"x": {"a.go"}, "y": {"a.go"}, "pkg": {"b.go"}}},
		{name: "a deleted file leaves its library", build: `go_library(name = "x", srcs = ["a.go", "gone.go"])`, want: map[string][]string{"x": {"a.go"}, "pkg": {"b.go"}}},
		{name: "a library with a file of another role stays as written", build: `go_library(name = "x", srcs = ["a.go", "c.go"])`, want: map[string][]string{"pkg": {"b.go"}}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			args := ownerArgs(t, load+tc.build+"\n", map[string]string{"c.go": "package a\n"})
			got := make(map[string][]string)
			for _, split := range LibrarySplits(args, ownedKinds, "go_library", "pkg", []string{"a.go", "b.go"}) {
				got[split.Name] = split.Srcs
			}
			if !maps.EqualFunc(got, tc.want, slices.Equal) {
				t.Errorf("got %q, want %q", got, tc.want)
			}
		})
	}
}
