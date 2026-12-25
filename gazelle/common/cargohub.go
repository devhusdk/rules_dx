package common

import (
	"fmt"
	"path"
	"strings"
	"sync"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazelbuild/buildtools/build"
)

type CargoHub struct {
	Name      string
	Repo      string
	Lock      string
	Workspace string
}

func (h CargoHub) Imported() error {
	if h.Repo != "" {
		return nil
	}
	return fmt.Errorf("MODULE.bazel declares the crate hub %q but does not import it; add %q to a use_repo call", h.Name, h.Name)
}

type cargoHubs struct {
	hubs []CargoHub
	err  error
}

var cargoHubCache sync.Map

func CargoHubs(repoRoot string) ([]CargoHub, error) {
	loaded, ok := cargoHubCache.Load(repoRoot)
	if !ok {
		hubs, err := readCargoHubs(repoRoot)
		loaded, _ = cargoHubCache.LoadOrStore(repoRoot, cargoHubs{hubs, err})
	}
	found := MustAs[cargoHubs](loaded)
	return found.hubs, found.err
}

func readCargoHubs(repoRoot string) ([]CargoHub, error) {
	module := loadModule(repoRoot)
	extensions := cargoExtensions(module.calls)
	type key struct {
		ext  extension
		name string
	}
	imported := map[key]string{}
	var tags []*build.CallExpr
	for _, call := range module.calls {
		ext := module.extensions[call]
		if !extensions[ext] {
			continue
		}
		if fn, ok := call.X.(*build.DotExpr); ok {
			if fn.Name == "from_cargo" {
				tags = append(tags, call)
			}
			continue
		}
		for _, arg := range call.List[1:] {
			if name, ok := stringValue(arg); ok {
				imported[key{ext, name}] = name
			} else if assign, assignOK := arg.(*build.AssignExpr); assignOK {
				if original, originalOK := stringValue(assign.RHS); originalOK {
					imported[key{ext, original}] = As[*build.Ident](assign.LHS).Name
				}
			}
		}
	}
	var hubs []CargoHub
	for _, call := range tags {
		name, nameOK := stringArg(call, "name")
		if !nameOK && !hasArg(call, "name") {
			name, nameOK = HubName("cargo"), true
		}
		lock, lockOK := stringArg(call, "cargo_lock")
		manifest, manifestOK := stringArg(call, "cargo_toml")
		if hasStarStar(call) || !nameOK || !lockOK || !manifestOK {
			start, _ := call.Span()
			return nil, fmt.Errorf("the from_cargo tag at line %d of the module file needs name, cargo_lock and cargo_toml as plain strings", start.Line)
		}
		if !inThisRepo(lock) || !inThisRepo(manifest) {
			continue
		}
		workspace := path.Dir(repoRelative(manifest))
		if workspace == "." {
			workspace = ""
		}
		hubs = append(hubs, CargoHub{
			Name:      name,
			Repo:      imported[key{module.extensions[call], name}],
			Lock:      repoRelative(lock),
			Workspace: workspace,
		})
	}
	return hubs, nil
}

func cargoExtensions(calls []*build.CallExpr) map[extension]bool {
	apparent := map[string]string{"rules_dx": "rules_dx", "rules_rs": "rules_rs"}
	for _, call := range calls {
		if fn, ok := call.X.(*build.Ident); !ok || fn.Name != "bazel_dep" && fn.Name != "module" {
			continue
		}
		name, _ := stringArg(call, "name")
		if repo, ok := stringArg(call, "repo_name"); ok && apparent[name] != "" {
			apparent[name] = repo
		}
	}
	return map[extension]bool{
		{"@" + apparent["rules_rs"] + "//rs:extensions.bzl", "crate"}:   true,
		{"@" + apparent["rules_dx"] + "//rust:extensions.bzl", "cargo"}: true,
		{"//rust:extensions.bzl", "cargo"}:                              true,
	}
}

func hasArg(call *build.CallExpr, key string) bool {
	for _, arg := range call.List {
		if assign, ok := arg.(*build.AssignExpr); ok {
			if lhs, lhsOK := assign.LHS.(*build.Ident); lhsOK && lhs.Name == key {
				return true
			}
		}
	}
	return false
}

func inThisRepo(value string) bool {
	parsed, err := label.Parse(strings.Replace(value, "@@//", "//", 1))
	return err == nil && (parsed.Repo == "" || parsed.Repo == "@")
}
