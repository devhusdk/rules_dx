package common

import (
	"path"

	"github.com/bazelbuild/bazel-gazelle/config"
)

var flutterDesktopFolders = map[string]bool{"linux": true, "windows": true}

func FlutterDesktopFolder(c *config.Config, rel string) (string, bool) {
	for dir := rel; dir != "" && dir != "."; dir = path.Dir(dir) {
		app := path.Dir(dir)
		if app == "." {
			app = ""
		}
		if flutterDesktopFolders[path.Base(dir)] && IsFile(c, path.Join(app, "pubspec.yaml")) && IsFile(c, path.Join(dir, "CMakeLists.txt")) {
			return dir, true
		}
	}
	return "", false
}
