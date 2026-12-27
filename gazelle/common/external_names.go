package common

import (
	"encoding/json"
	"fmt"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
)

const (
	RebarConfig     = "rebar.config"
	ErlangAppImport = "app:"
)

type juliaLockManifest map[string]json.RawMessage

func (m juliaLockManifest) Lookup(repo, name string) ([]label.Label, string) {
	if _, ok := m[name]; ok {
		return []label.Label{{Repo: repo, Name: name}}, ""
	}
	entry := registryEntry("julia")
	return nil, fmt.Sprintf("no package in %s provides %s; add it to %s", entry.Lock, name, entry.Manifest)
}

func parseJuliaLockManifest(content []byte, _ string) (externalManifest, error) {
	var lock juliaLockManifest
	if err := json.Unmarshal(content, &lock); err != nil {
		return nil, err
	}
	return lock, nil
}
