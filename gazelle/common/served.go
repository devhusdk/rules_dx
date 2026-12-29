package common

import (
	"encoding/json"
	"os"
	"path"
	"path/filepath"
	"slices"

	"github.com/bazelbuild/bazel-gazelle/config"
)

type servedFolder struct {
	Folder   string   `json:"folder"`
	Packages []string `json:"packages"`
}

var servedFolders = func() []servedFolder {
	var languages map[string]struct {
		Folders []servedFolder `json:"served_folders"`
	}
	if err := json.Unmarshal(languagesJSON, &languages); err != nil {
		panic("languages.json: " + err.Error())
	}
	var folders []servedFolder
	for _, language := range languages {
		folders = append(folders, language.Folders...)
	}
	return folders
}()

func ServedFolder(repoRoot, rel string) bool {
	return slices.ContainsFunc(servedFolders, func(served servedFolder) bool {
		if path.Base(rel) != served.Folder {
			return false
		}
		data, err := os.ReadFile(filepath.Join(repoRoot, filepath.FromSlash(path.Dir(rel)), npmManifestFile))
		if err != nil {
			return false
		}
		var manifest packageJSON
		return json.Unmarshal(data, &manifest) == nil && slices.ContainsFunc(served.Packages, manifest.declares)
	})
}

func MergedFolder(c *config.Config, rel string) bool {
	for dir := range Ancestors(rel) {
		if ServedFolder(c.RepoRoot, dir) && !HasBuildFile(c, dir) {
			return true
		}
	}
	return false
}
