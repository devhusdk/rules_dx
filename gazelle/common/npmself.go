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

const (
	PackageJSONName      = "package_json"
	compiledManifestName = "compiled_manifest"
)

var entryFields = []string{"main", "module", "types", "typings", "browser", "bin", "exports", "imports"}

var exportConditions = [][]string{{"node", "import", "module-sync"}, {"node", "require", "module-sync"}}

func ResolvesThroughManifest(c *config.Config, dir string) (bool, error) {
	manifest, err := readPackageJSON(c, path.Join(dir, npmManifestFile))
	var syntax *json.SyntaxError
	var wrongType *json.UnmarshalTypeError
	if errors.As(err, &syntax) || errors.As(err, &wrongType) {
		return false, nil
	}
	return err == nil && (manifest.exportsItself() || declared(manifest.Imports)), err
}

func NamesTypeScriptEntry(c *config.Config, dir string) (bool, error) {
	var fields map[string]any
	err := ReadManifest(c.RepoRoot, path.Join(dir, npmManifestFile), func(content []byte) error {
		return json.Unmarshal(content, &fields)
	})
	return err == nil && slices.ContainsFunc(entryFields, func(field string) bool { return namesTypeScript(fields[field]) }), err
}

func namesTypeScript(value any) bool {
	switch value := value.(type) {
	case string:
		ext := path.Ext(value)
		declaration := path.Ext(strings.TrimSuffix(value, ext)) == ".d"
		return !declaration && slices.Contains([]string{".ts", ".tsx", ".mts", ".cts"}, ext)
	case []any:
		return slices.ContainsFunc(value, namesTypeScript)
	case map[string]any:
		for _, entry := range value {
			if namesTypeScript(entry) {
				return true
			}
		}
	}
	return false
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
	return p.Name != "" && declared(p.Exports)
}

func declared(field json.RawMessage) bool { return len(field) > 0 && string(field) != "null" }

func isSubpathImport(spec string) bool { return strings.HasPrefix(spec, "#") }

func (p packageJSON) importTargets(spec string) []string {
	if !declared(p.Imports) {
		return nil
	}
	imports, err := hujson.Parse(p.Imports)
	if err != nil {
		return nil
	}
	entries, isObject := imports.Value.(*hujson.Object)
	if !isObject {
		return nil
	}
	value, matched, found := subpathEntry(entries, spec)
	if !found {
		return nil
	}
	var targets []string
	for _, conditions := range exportConditions {
		target := exportTarget(value, matched, conditions, importable)
		if target != "" && !slices.Contains(targets, target) {
			targets = append(targets, target)
		}
	}
	return targets
}

func inPackage(target string) bool { return strings.HasPrefix(target, "./") }

func importable(target string) bool {
	return inPackage(target) || target != "" && !strings.ContainsAny(target[:1], "./#")
}

type subpathImport struct {
	manifest label.Label
	files    []string
	packages []string
}

func subpathImportOf(c *config.Config, spec string) (subpathImport, bool) {
	state, ok := c.Exts[tsPathsKey].(*tsState)
	if !isSubpathImport(spec) || !ok || state == nil {
		return subpathImport{}, false
	}
	owner := OwningPackageJSON(c, state.rel)
	if owner == "" {
		return subpathImport{}, false
	}
	manifest, err := readPackageJSON(c, owner)
	if err != nil {
		return subpathImport{}, false
	}
	targets := manifest.importTargets(spec)
	dir := strings.TrimSuffix(strings.TrimSuffix(owner, npmManifestFile), "/")
	found := subpathImport{manifest: label.New("", dir, PackageJSONName)}
	for _, target := range targets {
		if inPackage(target) {
			found.files = append(found.files, path.Join(dir, target))
		} else {
			found.packages = append(found.packages, target)
		}
	}
	return found, len(targets) > 0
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
		return exportTarget(exports, "", conditions, inPackage)
	}
	value, matched, found := subpathEntry(entries, subpath)
	if !found {
		return ""
	}
	return exportTarget(value, matched, conditions, inPackage)
}

func subpathEntry(entries *hujson.Object, subpath string) (hujson.Value, string, bool) {
	var best, matched string
	var target hujson.Value
	for _, member := range entries.Members {
		key := memberName(member)
		if key == subpath {
			return member.Value, "", true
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
	return target, matched, best != ""
}

func exportTarget(value hujson.Value, matched string, conditions []string, accept func(string) bool) string {
	switch v := value.Value.(type) {
	case hujson.Literal:
		if v.Kind() == '"' && accept(v.String()) {
			return strings.ReplaceAll(v.String(), "*", matched)
		}
	case *hujson.Array:
		for _, element := range v.Elements {
			if target := exportTarget(element, matched, conditions, accept); target != "" {
				return target
			}
		}
	case *hujson.Object:
		for _, member := range v.Members {
			if key := memberName(member); key != "default" && !slices.Contains(conditions, key) {
				continue
			}
			if target := exportTarget(member.Value, matched, conditions, accept); target != "" {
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
