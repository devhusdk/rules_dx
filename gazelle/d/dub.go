package d

import (
	"encoding/json"
	"maps"
	"os"
	"path/filepath"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"
)

type dubProject struct {
	Name              string                     `json:"name"`
	TargetType        string                     `json:"targetType"`
	SourcePaths       []string                   `json:"sourcePaths"`
	ImportPaths       []string                   `json:"importPaths"`
	StringImportPaths []string                   `json:"stringImportPaths"`
	Dependencies      map[string]json.RawMessage `json:"dependencies"`
	Versions          []string                   `json:"versions"`
	Libs              []string                   `json:"libs"`
	uncarried         []string
}

var uncarriedSettings = []string{"dflags", "lflags", "debugVersions"}

func parseDubProject(content []byte) (*dubProject, error) {
	var p dubProject
	if err := common.UnmarshalJSONC(common.StripBOM(content), &p); err != nil {
		return nil, err
	}
	var keys map[string]json.RawMessage
	if err := common.UnmarshalJSONC(common.StripBOM(content), &keys); err != nil {
		return nil, err
	}
	for _, key := range slices.Sorted(maps.Keys(keys)) {
		setting, platform, suffixed := strings.Cut(key, "-")
		switch {
		case slices.Contains(uncarriedSettings, setting):
			p.uncarried = append(p.uncarried, key)
		case suffixed && platform != "" && (setting == "versions" || setting == "libs"):
			p.uncarried = append(p.uncarried, key)
		}
	}
	return &p, nil
}

func (p *dubProject) Roots(dir string) []string {
	switch {
	case len(p.ImportPaths) > 0:
		return p.ImportPaths
	case len(p.SourcePaths) > 0:
		return p.SourcePaths
	}
	for _, d := range []string{"source", "src"} {
		if info, err := os.Stat(filepath.Join(dir, d)); err == nil && info.IsDir() {
			return []string{d}
		}
	}
	return nil
}
