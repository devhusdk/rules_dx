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
	springStarter     = "org_springframework_boot_spring_boot_starter"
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
	packages     map[string][]string
	applications map[string]bool
	scans        map[string][]string
}

func scannedOf(c *config.Config) scannedPackages {
	return Cached(c, "scanned packages", "", func() scannedPackages {
		return scannedPackages{libraries: map[string][]string{}, packages: map[string][]string{}, applications: map[string]bool{}, scans: map[string][]string{}}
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

func noteSpringApplication(args language.GenerateArgs, sources []ParsedSource) {
	if !startsSpringApplication(sources) {
		return
	}
	found := scannedOf(args.Config)
	found.applications[args.Rel] = true
	for _, src := range sources {
		found.scans[args.Rel] = UnionStrings(found.scans[args.Rel], src.Scans)
	}
}

func addScannedLibraries(args language.GenerateArgs, libraryKind string, result language.GenerateResult, parse func(content []byte) ParsedSource) {
	found := scannedOf(args.Config)
	var names []string
	for _, r := range result.Gen {
		if r.Kind() != libraryKind {
			continue
		}
		names = append(names, r.Name())
		l := label.New("", args.Rel, r.Name()).String()
		for _, src := range readParsed(args, r.AttrStrings("srcs"), parse) {
			if src.Package != "" {
				found.packages[l] = UnionStrings(found.packages[l], []string{src.Package})
			}
		}
	}
	if args.File != nil {
		for _, r := range args.File.Rules {
			if r.Kind() == libraryKind && !slices.ContainsFunc(result.Empty, func(empty *rule.Rule) bool { return empty.Name() == r.Name() }) {
				names = append(names, r.Name())
			}
		}
	}
	for _, name := range names {
		l := label.New("", args.Rel, name).String()
		found.libraries[args.Rel] = UnionStrings(found.libraries[args.Rel], []string{l})
	}
}

func within(base, dir string) bool {
	_, ok := dirWithin(base, dir)
	return ok
}

func librariesScannedBy(c *config.Config, root, rel string) []string {
	found := scannedOf(c)
	var out []string
	for _, dir := range slices.Sorted(maps.Keys(found.libraries)) {
		if dir == rel || within(root, dir) || slices.ContainsFunc(strings.Split(dir, "/"), isTestSet) {
			continue
		}
		for _, l := range found.libraries[dir] {
			if slices.ContainsFunc(found.packages[l], func(pkg string) bool {
				return slices.ContainsFunc(found.scans[root], func(scan string) bool { return pkg == scan || strings.HasPrefix(pkg, scan+".") })
			}) {
				out = append(out, l)
			}
		}
	}
	return out
}

func addPackageScan(args language.GenerateArgs, r, old *rule.Rule, root string) {
	if len(scannedOf(args.Config).scans[root]) == 0 {
		return
	}
	target := r
	if old != nil {
		target = old
	}
	var written []string
	if old != nil {
		written = old.AttrStrings(runtimeDepsAttr)
	}
	WhenResolved(r, func(c *config.Config) {
		labels := librariesScannedBy(c, root, args.Rel)
		if len(labels) == 0 || KeptAttr(target, runtimeDepsAttr) {
			return
		}
		noticeAdded(args, r, written, labels, springScans)
		if target.Attr(runtimeDepsAttr) == nil {
			target.SetAttr(runtimeDepsAttr, labels)
			return
		}
		appendLabels(target, labels)
	})
}

func noticeMissingStarters(args language.GenerateArgs, r *rule.Rule) {
	if !scannedOf(args.Config).applications[args.Rel] {
		return
	}
	starters := catalogLabels(args.Config, args.Rel, func(m *mavenManifest, _ string) []string {
		return slices.DeleteFunc(slices.Sorted(maps.Keys(m.listed)), func(name string) bool {
			return !strings.HasPrefix(name, springStarter) || strings.HasSuffix(name, "_test")
		})
	})
	has := r.AttrStrings(runtimeDepsAttr)
	if old := writtenRule(args, r); old != nil {
		has = UnionStrings(has, old.AttrStrings(runtimeDepsAttr))
	}
	if len(starters) == 0 || slices.ContainsFunc(starters, func(l string) bool { return slices.Contains(has, l) }) {
		return
	}
	buildFile := BuildFilePath(args.Config, args.Rel)
	depNotices.add(BuildNotice{Path: buildFile, Message: fmt.Sprintf(
		"%s %q in %s has none of the Spring Boot starters the version catalog lists (%s), and no import names one; list those the application runs with in the %s bundle of the catalog",
		r.Kind(), r.Name(), buildFile, strings.Join(starters, ", "), runtimeBundle,
	)})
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
	if root != "" || !test && scannedOf(args.Config).applications[args.Rel] {
		addPackageScan(args, r, old, root)
	}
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
	noticeAdded(args, r, written, labels, reason)
}

func noticeAdded(args language.GenerateArgs, r *rule.Rule, written, labels []string, reason string) {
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
