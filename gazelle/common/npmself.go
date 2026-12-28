package common

import (
	"encoding/json"
	"errors"
	"path"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/tailscale/hujson"
)

const PackageJSONName = "package_json"

var exportConditions = [][]string{{"node", "import", "module-sync"}, {"node", "require", "module-sync"}}

func ExportsItself(c *config.Config, dir string) (bool, error) {
	manifest, err := readPackageJSON(c, path.Join(dir, npmManifestFile))
	var syntax *json.SyntaxError
	var wrongType *json.UnmarshalTypeError
	if errors.As(err, &syntax) || errors.As(err, &wrongType) {
		return false, nil
	}
	return err == nil && manifest.exportsItself(), err
}

func ModuleManifestDir(c *config.Config, dir string) (string, bool, error) {
	manifestDir, ok := NearestDir(c, dir, npmManifestFile)
	if !ok {
		return "", false, nil
	}
	manifest, err := readPackageJSON(c, path.Join(manifestDir, npmManifestFile))
	return manifestDir, err == nil && manifest.Type == "module", err
}

func (p packageJSON) exportsItself() bool {
	return p.Name != "" && len(p.Exports) > 0 && string(p.Exports) != "null"
}

type selfImport struct {
	manifest label.Label
	files    []string
}

func selfImportOf(c *config.Config, name string) (selfImport, bool) {
	state, ok := c.Exts[tsPathsKey].(*tsState)
	if !ok || state == nil {
		return selfImport{}, false
	}
	owner := OwningPackageJSON(c, state.rel)
	if owner == "" {
		return selfImport{}, false
	}
	manifest, err := readPackageJSON(c, owner)
	if err != nil || !manifest.exportsItself() || NpmPackageName(name) != manifest.Name {
		return selfImport{}, false
	}
	exports, err := hujson.Parse(manifest.Exports)
	if err != nil {
		return selfImport{}, false
	}
	dir := strings.TrimSuffix(strings.TrimSuffix(owner, npmManifestFile), "/")
	self := selfImport{manifest: label.New("", dir, PackageJSONName)}
	for _, conditions := range exportConditions {
		target := exportedFile(exports, "."+strings.TrimPrefix(name, manifest.Name), conditions)
		if file := path.Join(dir, target); target != "" && !slices.Contains(self.files, file) {
			self.files = append(self.files, file)
		}
	}
	return self, true
}

func exportedFile(exports hujson.Value, subpath string, conditions []string) string {
	entries, isObject := exports.Value.(*hujson.Object)
	if !isObject || len(entries.Members) == 0 || !strings.HasPrefix(memberName(entries.Members[0]), ".") {
		if subpath != "." {
			return ""
		}
		return exportTarget(exports, "", conditions)
	}
	var best, matched string
	var target hujson.Value
	for _, member := range entries.Members {
		key := memberName(member)
		if key == subpath {
			return exportTarget(member.Value, "", conditions)
		}
		prefix, suffix, pattern := strings.Cut(key, "*")
		if !pattern || len(subpath) < len(prefix)+len(suffix) || !strings.HasPrefix(subpath, prefix) || !strings.HasSuffix(subpath, suffix) {
			continue
		}
		bestPrefix, _, _ := strings.Cut(best, "*")
		if best == "" || len(prefix) > len(bestPrefix) || len(prefix) == len(bestPrefix) && len(key) > len(best) {
			best, matched, target = key, subpath[len(prefix):len(subpath)-len(suffix)], member.Value
		}
	}
	if best == "" {
		return ""
	}
	return exportTarget(target, matched, conditions)
}

func exportTarget(value hujson.Value, matched string, conditions []string) string {
	switch v := value.Value.(type) {
	case hujson.Literal:
		if v.Kind() == '"' && strings.HasPrefix(v.String(), "./") {
			return strings.ReplaceAll(v.String(), "*", matched)
		}
	case *hujson.Array:
		for _, element := range v.Elements {
			if target := exportTarget(element, matched, conditions); target != "" {
				return target
			}
		}
	case *hujson.Object:
		for _, member := range v.Members {
			if key := memberName(member); key != "default" && !slices.Contains(conditions, key) {
				continue
			}
			if target := exportTarget(member.Value, matched, conditions); target != "" {
				return target
			}
		}
	}
	return ""
}

func memberName(member hujson.ObjectMember) string {
	if name, ok := member.Name.Value.(hujson.Literal); ok {
		return name.String()
	}
	return ""
}
