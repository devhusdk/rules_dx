package common

import (
	"fmt"
	"maps"
	"os"
	"path/filepath"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/buildtools/build"
)

const (
	springPackage     = "org.springframework.boot."
	springApplication = springPackage + "autoconfigure.SpringBootApplication"
	ktorTestPackage   = "io.ktor.server.testing."
	springScans       = "Spring Boot scans the packages under the application"
	ktorLoads         = "a Ktor test loads the modules the application config names"
)

var ktorConfigs = []string{"application.conf", "application.yaml", "application.yml"}

func startsKtorTest(sources []ParsedSource) bool {
	return slices.ContainsFunc(sources, func(src ParsedSource) bool {
		return slices.ContainsFunc(src.Imports, func(name string) bool { return strings.HasPrefix(name, ktorTestPackage) })
	})
}

func ktorMainRoot(c *config.Config, rel string) (string, bool) {
	dirs := strings.Split(mainFolder(rel), "/")
	for i := 0; i+1 < len(dirs); i++ {
		if dirs[i] != "src" || dirs[i+1] != mainSourceSet {
			continue
		}
		root := strings.Join(dirs[:i+2], "/")
		return root, slices.ContainsFunc(ktorConfigs, func(name string) bool {
			_, err := os.Stat(filepath.Join(c.RepoRoot, filepath.FromSlash(root), "resources", name))
			return err == nil
		})
	}
	return "", false
}

type scannedPackages struct {
	libraries    map[string][]string
	applications map[string]bool
}

func scannedOf(c *config.Config) scannedPackages {
	return Cached(c, "scanned packages", "", func() scannedPackages {
		return scannedPackages{libraries: make(map[string][]string), applications: make(map[string]bool)}
	})
}

func startsSpringApplication(sources []ParsedSource) bool {
	return slices.ContainsFunc(sources, func(src ParsedSource) bool {
		return slices.Contains(src.Imports, springApplication) || slices.Contains(src.Imports, springPackage+"autoconfigure.*")
	})
}

func startsSpringTest(sources []ParsedSource) bool {
	return slices.ContainsFunc(sources, func(src ParsedSource) bool {
		return slices.ContainsFunc(src.Imports, func(name string) bool {
			return strings.HasPrefix(name, springPackage) && strings.HasSuffix(name, "Test")
		})
	})
}

func addScannedLibraries(args language.GenerateArgs, libraryKind string, result language.GenerateResult) {
	var names []string
	for _, r := range result.Gen {
		if r.Kind() == libraryKind {
			names = append(names, r.Name())
		}
	}
	if args.File != nil {
		for _, r := range args.File.Rules {
			if r.Kind() == libraryKind && !slices.ContainsFunc(result.Empty, func(empty *rule.Rule) bool { return empty.Name() == r.Name() }) {
				names = append(names, r.Name())
			}
		}
	}
	found := scannedOf(args.Config)
	for _, name := range names {
		l := label.New("", args.Rel, name).String()
		found.libraries[args.Rel] = UnionStrings(found.libraries[args.Rel], []string{l})
	}
}

func within(base, dir string) bool {
	_, ok := dirWithin(base, dir)
	return ok
}

func librariesUnder(c *config.Config, root string) []string {
	found := scannedOf(c)
	var out []string
	for _, dir := range slices.Sorted(maps.Keys(found.libraries)) {
		if within(root, dir) {
			out = append(out, found.libraries[dir]...)
		}
	}
	return out
}

func mainFolder(rel string) string {
	dirs := strings.Split(rel, "/")
	for i := 0; i+1 < len(dirs); i++ {
		if dirs[i] == "src" && isTestSet(dirs[i+1]) {
			dirs[i+1] = mainSourceSet
			break
		}
	}
	return strings.Join(dirs, "/")
}

func testScanRoot(c *config.Config, rel string) (string, bool) {
	found := scannedOf(c)
	for _, start := range []string{mainFolder(rel), rel} {
		for dir := start; ; dir = parentDir(dir) {
			if found.applications[dir] {
				return dir, true
			}
			if dir == "" {
				break
			}
		}
	}
	return "", false
}

func binaryScanLabels(c *config.Config, rel string) []string {
	if !scannedOf(c).applications[rel] {
		return nil
	}
	var out []string
	for _, l := range librariesUnder(c, rel) {
		parsed, err := label.Parse(l)
		if err == nil && parsed.Pkg != rel {
			out = append(out, l)
		}
	}
	return out
}

func scannedByBinary(c *config.Config, rel, value string) bool {
	parsed, err := label.Parse(value)
	return err == nil && scannedOf(c).applications[rel] && parsed.Repo == "" && !parsed.Relative &&
		parsed.Pkg != rel && within(rel, parsed.Pkg)
}

func addScannedLabels(args language.GenerateArgs, r *rule.Rule, test bool, sources []ParsedSource) {
	var root string
	var labels []string
	reason := springScans
	switch {
	case !test:
		root, labels = args.Rel, binaryScanLabels(args.Config, args.Rel)
	case startsSpringTest(sources):
		dir, ok := testScanRoot(args.Config, args.Rel)
		if !ok {
			return
		}
		root, labels = dir, librariesUnder(args.Config, dir)
	case startsKtorTest(sources):
		dir, ok := ktorMainRoot(args.Config, args.Rel)
		if !ok {
			return
		}
		root, labels, reason = dir, librariesUnder(args.Config, dir), ktorLoads
	}
	old := writtenRule(args, r)
	appended := test && old != nil && old.Attr(runtimeDepsAttr) != nil
	if appended {
		dropGonePackages(args, old, root)
	}
	if len(labels) == 0 {
		return
	}
	noticeScannedLabels(args, r, old, labels, reason)
	if appended {
		appendLabels(old, labels)
		return
	}
	r.SetAttr(runtimeDepsAttr, UnionStrings(r.AttrStrings(runtimeDepsAttr), labels))
}

func dropGonePackages(args language.GenerateArgs, old *rule.Rule, root string) {
	list, literal := old.Attr(runtimeDepsAttr).(*build.ListExpr)
	if !literal || KeptAttr(old, runtimeDepsAttr) {
		return
	}
	rest := *list
	rest.List = slices.DeleteFunc(slices.Clone(list.List), func(item build.Expr) bool {
		text, plain := item.(*build.StringExpr)
		if !plain || rule.ShouldKeep(item) {
			return false
		}
		parsed, err := label.Parse(text.Value)
		if err != nil || parsed.Repo != "" || parsed.Relative || !within(root, parsed.Pkg) {
			return false
		}
		_, err = os.Stat(filepath.Join(args.Config.RepoRoot, filepath.FromSlash(parsed.Pkg)))
		return os.IsNotExist(err)
	})
	if len(rest.List) != len(list.List) {
		old.SetAttr(runtimeDepsAttr, &rest)
	}
}

func noticeScannedLabels(args language.GenerateArgs, r, old *rule.Rule, labels []string, reason string) {
	var written []string
	if old != nil {
		written = old.AttrStrings(runtimeDepsAttr)
	}
	added := slices.DeleteFunc(slices.Clone(labels), func(l string) bool { return slices.Contains(written, l) })
	if len(added) == 0 {
		return
	}
	buildFile := BuildFilePath(args.Config, args.Rel)
	depNotices.add(BuildNotice{Path: buildFile, Message: fmt.Sprintf(
		"%s %q in %s: added %s to runtime_deps because %s",
		r.Kind(), r.Name(), buildFile, strings.Join(added, ", "), reason,
	)})
}
