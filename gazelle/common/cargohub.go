package common

import (
	"errors"
	"fmt"
	"path"
	"slices"
	"sync"
)

type CargoHub struct {
	Name      string
	Repo      string
	Lock      string
	Workspace string
	unread    string
}

func (h CargoHub) Imported() error {
	if h.Repo != "" {
		return nil
	}
	if h.unread != "" {
		return errors.New(h.unread)
	}
	return fmt.Errorf("MODULE.bazel declares the crate hub %q but does not import it; add %q to a use_repo call", h.Name, h.Name)
}

const (
	cargoLockAttr = "cargo_lock"
	fromCargo     = "from_cargo"
)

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

func UsesCargo(repoRoot string) bool {
	return slices.ContainsFunc(ModuleTags(repoRoot), func(tag ModuleTag) bool {
		return tag.Class == fromCargo && tag.Extension.readsCargo()
	})
}

func readCargoHubs(repoRoot string) ([]CargoHub, error) {
	for _, use := range loadModule(repoRoot).unread {
		if use.extension.readsCargo() {
			return nil, errors.New(use.problem)
		}
	}
	var hubs []CargoHub
	for _, tag := range ModuleTags(repoRoot) {
		if tag.Class != fromCargo || !tag.Extension.readsCargo() {
			continue
		}
		if tag.Extension.Unread != "" {
			return nil, errors.New(tag.Extension.Unread)
		}
		values := map[string]string{"name": HubName("cargo")}
		for _, key := range []string{"name", cargoLockAttr, "cargo_toml"} {
			value, state := tag.String(key)
			switch {
			case state == TagStringComputed:
				return nil, errors.New(tag.computed(key))
			case state == TagStringRead:
				values[key] = value
			case values[key] == "":
				return nil, fmt.Errorf("%s: %s.%s has no %s; add it", tag.Position(), tag.Proxy, tag.Class, key)
			}
		}
		lock, lockLocal := tag.LocalFile(values[cargoLockAttr])
		manifest, manifestLocal := tag.LocalFile(values["cargo_toml"])
		if !lockLocal || !manifestLocal {
			continue
		}
		workspace := path.Dir(manifest)
		if workspace == "." {
			workspace = ""
		}
		hub := CargoHub{Name: values["name"], Lock: lock, Workspace: workspace}
		if repo, imported := tag.Imported(hub.Name); imported {
			hub.Repo = repo
		} else {
			hub.unread = tag.unreadImport(hub.Name)
		}
		hubs = append(hubs, hub)
	}
	return hubs, nil
}

func (e ModuleExtension) readsCargo() bool {
	return e.Unread != "" ||
		e.Module == "rules_rs" && e.File == "//rs:extensions.bzl" && e.Name == "crate" ||
		e.Module == rulesDxModule && e.File == "//rust:extensions.bzl" && e.Name == "cargo"
}
