package fortran

import (
	"cmp"
	"path"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/pelletier/go-toml/v2"
)

const (
	programDir  = "app"
	programFile = "main.f90"
)

type fpmProject struct {
	Executables []struct {
		SourceDir string `toml:"source-dir"`
		Main      string `toml:"main"`
	} `toml:"executable"`
}

func listedPrograms(c *config.Config, rel string) (map[string]bool, error) {
	for dir := range common.Ancestors(rel) {
		manifest := path.Join(dir, common.ManifestName(ecosystem))
		found, err := common.HasManifest(c, manifest)
		if err != nil {
			return nil, err
		}
		if !found {
			continue
		}
		var project fpmProject
		err = common.ReadManifest(c.RepoRoot, manifest, func(content []byte) error {
			return toml.Unmarshal(common.StripBOM(content), &project)
		})
		if err != nil {
			return nil, err
		}
		programs := make(map[string]bool)
		for _, program := range project.Executables {
			programs[path.Join(dir, cmp.Or(program.SourceDir, programDir), cmp.Or(program.Main, programFile))] = true
		}
		return programs, nil
	}
	return nil, nil
}
