package common

import (
	"encoding/json"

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
	return nil, registryEntry("julia").notProvided(name)
}

func parseJuliaLockManifest(content []byte, _ string) (externalManifest, error) {
	var lock juliaLockManifest
	if err := json.Unmarshal(content, &lock); err != nil {
		return nil, err
	}
	return lock, nil
}
