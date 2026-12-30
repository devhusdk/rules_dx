package common

import (
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/buildtools/build"
	"github.com/devhusdk/rules_dx/gazelle/common/treesitter"
)

const (
	jestRunner   = "jest"
	vitestRunner = "vitest"
	vitestStem   = "vitest.config"
	jestStem     = "jest.config"
	viteStem     = "vite.config"

	browsersAttr          = "browsers"
	vitestBrowserProvider = "@vitest/browser-playwright"
)

var vitestEngines = []string{"chromium", "firefox", "webkit"}

var vitestAttrs = []string{"config", "node_modules", "package_json"}

var vitestPackages = []string{"@vitest/coverage-istanbul", "@vitest/coverage-v8", "happy-dom", "jsdom", vitestRunner}

func (p packageJSON) declares(name string) bool {
	_, dep := p.Dependencies[name]
	_, dev := p.DevDependencies[name]
	return dep || dev
}

func nearestDeclaring(c *config.Config, rel string, names ...string) (dir string, manifest packageJSON, found bool, err error) {
	for dir = range Ancestors(rel) {
		linked := true
		if dir != "" {
			if linked, err = npmBelow(c, dir); err != nil {
				return "", packageJSON{}, false, err
			}
		}
		if !linked {
			continue
		}
		if manifest, err = readPackageJSON(c, path.Join(dir, npmManifestFile)); err != nil {
			return "", packageJSON{}, false, err
		}
		if slices.ContainsFunc(names, manifest.declares) {
			return dir, manifest, true, nil
		}
	}
	return "", packageJSON{}, false, nil
}

func DeclaresVitest(c *config.Config, dir string) (bool, error) {
	manifest, err := readPackageJSON(c, path.Join(dir, npmManifestFile))
	return err == nil && manifest.declares(vitestRunner), err
}

func moduleNamed(c *config.Config, dir, stem string) string {
	for _, ext := range JSModuleExts {
		if name := stem + ext; IsFile(c, path.Join(dir, name)) && !Excluded(c, path.Join(dir, name)) {
			return name
		}
	}
	return ""
}

func runsJest(c *config.Config, rel string) (bool, error) {
	_, _, declared, err := nearestDeclaring(c, rel, vitestRunner, jestRunner, "jest-cli")
	if err != nil || !declared {
		return false, err
	}
	runner, err := usualRunner(c, rel)
	return runner == jestRunner, err
}

func usualRunner(c *config.Config, rel string) (string, error) {
	top, manifest, _, err := nearestDeclaring(c, rel, vitestRunner, jestRunner, "jest-cli")
	if err != nil {
		return "", err
	}
	if !manifest.declares(vitestRunner) {
		return jestRunner, nil
	}
	if !manifest.declares(jestRunner) && !manifest.declares("jest-cli") {
		return vitestRunner, nil
	}
	for dir := range Ancestors(rel) {
		if JestConfig(c, dir) != "" || moduleNamed(c, dir, jestStem) != "" {
			return jestRunner, nil
		}
		if moduleNamed(c, dir, vitestStem) != "" {
			return vitestRunner, nil
		}
		if dir == top {
			break
		}
	}
	return jestRunner, nil
}

func vitestConfig(args language.GenerateArgs, top string) (dir, file, stem string) {
	for dir = range Ancestors(args.Rel) {
		for _, stem = range []string{vitestStem, viteStem} {
			if file = moduleNamed(args.Config, dir, stem); file != "" {
				return dir, file, stem
			}
		}
		if dir == top {
			break
		}
	}
	return "", "", ""
}

func vitestBrowsers(c *config.Config, dir, file string) ([]string, error) {
	content, err := ReadSource(filepath.Join(c.RepoRoot, filepath.FromSlash(dir), file))
	if err != nil || !slices.Contains(packagesOf(ParseImportRefs(content, dir)), vitestBrowserProvider) {
		return nil, err
	}
	if named := namedEngines(content); len(named) != 0 {
		return named, nil
	}
	return vitestEngines[:1], nil
}

func namedEngines(src []byte) []string {
	tree, lang := parseJS(src)
	defer tree.Release()
	if tree.Root == nil {
		return nil
	}
	var named []string
	treesitter.Walk(tree.Root, func(n *treesitter.Node) bool {
		if n.Type(lang) != "pair" {
			return true
		}
		key, value := n.ChildByFieldName("key", lang), n.ChildByFieldName("value", lang)
		if key == nil || value == nil || strings.Trim(treesitter.Text(key, src), `"'`) != "browser" {
			return true
		}
		if engine, _, ok := parseQuoted(src, int(value.StartByte())); ok && slices.Contains(vitestEngines, engine) {
			named = append(named, engine)
		}
		return true
	})
	slices.Sort(named)
	return slices.Compact(named)
}

func configLibrary(args language.GenerateArgs, dir, file, stem string) string {
	name, build := strings.ReplaceAll(stem, ".", "_"), args.File
	if dir != args.Rel {
		build = BuildFile(args.Config, dir)
	}
	if build != nil {
		for _, r := range build.Rules {
			if strings.HasSuffix(r.Kind(), "_library") && slices.Contains(LocalSources(build, r, "srcs"), file) {
				name = r.Name()
				break
			}
		}
	}
	return label.New("", dir, name).Rel("", args.Rel).String()
}

func vitestSettings(args language.GenerateArgs) (settings map[string]string, found bool, err error) {
	dir, _, found, err := nearestDeclaring(args.Config, args.Rel, vitestRunner)
	if err != nil || !found {
		return nil, false, err
	}
	settings = map[string]string{"config": ""}
	if configDir, file, stem := vitestConfig(args, dir); file != "" {
		settings["config"] = configLibrary(args, configDir, file, stem)
		browsers, readErr := vitestBrowsers(args.Config, configDir, file)
		if readErr != nil {
			return nil, false, readErr
		}
		if len(browsers) != 0 {
			settings[browsersAttr] = strings.Join(browsers, ",")
		}
	}
	if dir != "" {
		settings["node_modules"] = "//" + dir + RootNodeModules[len("//"):]
		settings["package_json"] = "//" + dir + RootPackageJSON[len("//"):]
	}
	return settings, true, nil
}

func IsVitest(r *rule.Rule) bool { return r.AttrString("runner") == vitestRunner }

func ofVitest(match func(value string) bool) attrCheck {
	return textValue(func(_ language.GenerateArgs, r *rule.Rule, value string) bool { return IsVitest(r) && match(value) })
}

func vitestSuffix(suffixes ...string) attrCheck {
	return ofVitest(func(value string) bool {
		return slices.ContainsFunc(suffixes, func(suffix string) bool { return strings.HasSuffix(value, ":"+suffix) })
	})
}

func isVitestConfig(args language.GenerateArgs, r *rule.Rule, value string) bool {
	if !IsVitest(r) || args.Config == nil {
		return false
	}
	settings, found, err := vitestSettings(args)
	return err == nil && found && settings["config"] == value
}

func applyVitest(args language.GenerateArgs, r, existing *rule.Rule, settings map[string]string) {
	r.SetAttr("runner", vitestRunner)
	if settings[browsersAttr] != "" {
		r.SetAttr(browsersAttr, strings.Split(settings[browsersAttr], ","))
	}
	entries := NewEntries(args, nil)
	for _, attr := range vitestAttrs {
		want := settings[attr]
		if want != "" {
			r.SetAttr(attr, want)
		}
		if existing == nil || existing.Attr(attr) == nil {
			continue
		}
		if written, text := existing.Attr(attr).(*build.StringExpr); text && written.Value != want && !slices.Contains(entries.EditedAttrs(existing), attr) {
			existing.DelAttr(attr)
		}
	}
}
