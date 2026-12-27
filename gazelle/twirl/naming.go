package twirl

import (
	"path"
	"slices"
	"strings"

	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/devhusdk/rules_dx/gazelle/common"
)

const viewsFolder = "views"

var sourceFolders = []string{languageName, "scala", "java", "kotlin"}

var jvmExts = []string{".scala", ".java", ".kt"}

func splitFolders(dir string) []string {
	return strings.FieldsFunc(dir, func(r rune) bool { return r == '/' })
}

func templateName(file string) (pkg, object string) {
	dir, base := path.Split(file)
	stem, format, _ := strings.Cut(base, ".scala.")
	folders := splitFolders(dir)
	if !slices.Contains(folders, viewsFolder) {
		return strings.Join(append(folders, format), "."), stem
	}
	var parts []string
	for _, folder := range folders {
		parts = append(parts, folder)
		if folder == viewsFolder {
			parts = append(parts, format)
		}
	}
	return strings.Join(parts, "."), stem
}

func templateIDs(templatePackage, src string) []string {
	pkg, object := templateName(path.Join(strings.ReplaceAll(templatePackage, ".", "/"), src))
	ids := []string{pkg, pkg + "." + object}
	parts := strings.Split(pkg, ".")
	for end := len(parts) - 1; end > 0 && slices.Contains(parts[:end], viewsFolder); end-- {
		ids = append(ids, strings.Join(parts[:end], "."))
	}
	return ids
}

func templatePackage(c *config.Config, rel string) string {
	folders := splitFolders(rel)
	if root := sourceSet(folders); root > 0 {
		return strings.Join(folders[root:], ".")
	}
	if root := playApp(c, folders); root > 0 {
		return strings.Join(folders[root:], ".")
	}
	if views := slices.Index(folders, viewsFolder); views >= 0 {
		return strings.Join(folders[views:], ".")
	}
	return ""
}

func sourceSet(folders []string) int {
	for i, folder := range folders {
		if folder == "src" && i+2 < len(folders) && isSourceFolder(folders[i+2]) {
			return i + 3
		}
	}
	return 0
}

func isSourceFolder(name string) bool {
	return slices.Contains(sourceFolders, name) || strings.HasPrefix(name, "scala-")
}

func playApp(c *config.Config, folders []string) int {
	app := 0
	for i, folder := range folders {
		if folder != "app" {
			continue
		}
		if slices.Contains(common.Folders(c, path.Join(folders[:i]...)), "conf") {
			return i + 1
		}
		if app == 0 {
			app = i + 1
		}
	}
	return app
}

func isTemplateRoot(c *config.Config, rel string) bool {
	folders := splitFolders(rel)
	root := sourceSet(folders)
	if root == 0 || folders[root-1] != languageName {
		root = slices.Index(folders, viewsFolder) + 1
	}
	return root > 0 && (root == len(folders) || slices.ContainsFunc(jvmExts, func(ext string) bool { return common.HasFileWithExt(c, rel, ext) }))
}
