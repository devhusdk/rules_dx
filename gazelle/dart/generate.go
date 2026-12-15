package dart

import (
	"os"
	"path"
	"path/filepath"
	"slices"
	"sort"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
)

var pubManifestFile = common.ManifestName("pub")

func hasBuildFile(dir string) bool {
	for _, n := range []string{"BUILD", "BUILD.bazel"} {
		if _, err := os.Stat(filepath.Join(dir, n)); err == nil {
			return true
		}
	}
	return false
}

// dartFiles lists the .dart files under root, skipping the paths the pub
// package's BUILD file excludes with # gazelle:exclude.
func dartFiles(dir, root string, excludes []string) ([]string, error) {
	var out []string
	if _, err := os.Stat(filepath.Join(dir, root)); err != nil {
		return nil, nil
	}
	err := walkDart(dir, root, excludes, map[string]bool{}, &out)
	sort.Strings(out)
	return out, err
}

func walkDart(dir, rel string, excludes []string, active map[string]bool, out *[]string) error {
	p := filepath.Join(dir, filepath.FromSlash(rel))
	target, err := filepath.EvalSymlinks(p)
	if err != nil {
		return err
	}
	if active[target] {
		return nil
	}
	active[target] = true
	defer delete(active, target)
	entries, err := os.ReadDir(p)
	if err != nil {
		return err
	}
	for _, e := range entries {
		name := e.Name()
		child := rel + "/" + name
		if isExcluded(excludes, child) {
			continue
		}
		info, err := os.Stat(filepath.Join(p, name))
		if err != nil {
			return err
		}
		if info.IsDir() {
			if strings.HasPrefix(name, ".") {
				continue
			}
			if hasBuildFile(filepath.Join(p, name)) {
				return &nestedBuildError{rel: child}
			}
			if err := walkDart(dir, child, excludes, active, out); err != nil {
				return err
			}
			continue
		}
		if strings.HasSuffix(name, ".dart") {
			*out = append(*out, child)
		}
	}
	return nil
}

// excludePatterns returns the # gazelle:exclude patterns of the pub package's
// own BUILD file, which are relative to the package like the walked paths.
func excludePatterns(f *rule.File) []string {
	if f == nil {
		return nil
	}
	var out []string
	for _, d := range f.Directives {
		if d.Key == "exclude" {
			out = append(out, d.Value)
		}
	}
	return out
}

func isExcluded(patterns []string, rel string) bool {
	for _, p := range patterns {
		if ok, _ := path.Match(p, rel); ok {
			return true
		}
	}
	return false
}

// nestedPackage returns the directory between the pub package and rel that
// has its own BUILD file, or "" when rel belongs to the pub package.
func nestedPackage(dir, rel string) string {
	for d := path.Dir(rel); d != "."; d = path.Dir(d) {
		if hasBuildFile(filepath.Join(dir, filepath.FromSlash(d))) {
			return d
		}
	}
	return ""
}

type nestedBuildError struct{ rel string }

func (e *nestedBuildError) Error() string {
	return e.rel + " has its own BUILD file; a pub package is one Bazel package, so remove it or add # gazelle:exclude " + e.rel + " to this BUILD file"
}

func isTestFile(file string) bool { return strings.HasSuffix(file, "_test.dart") }

func isFile(p string) bool {
	info, err := os.Stat(p)
	return err == nil && !info.IsDir()
}

type entry struct {
	kind    string
	name    string
	main    string
	srcs    []string
	imports []string
	rule    *rule.Rule
}

func generateRules(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep common.Reporter) language.GenerateResult {
	fail := func(format string, a ...any) {
		rep.Fail(common.InPackage(args.Rel), "dart: "+args.Rel+": "+format, a...)
	}
	hasPubspec := false
	for _, f := range args.RegularFiles {
		if f == pubManifestFile {
			hasPubspec = true
		}
	}
	if !hasPubspec {
		return common.MergeStaleOwned(args.File, language.GenerateResult{}, kinds, func(r *rule.Rule) bool {
			refs := append(r.AttrStrings("srcs"), r.AttrString("main"))
			seen := false
			for _, ref := range refs {
				if ref == "" {
					continue
				}
				seen = true
				if _, err := os.Stat(filepath.Join(args.Dir, filepath.FromSlash(ref))); err == nil {
					return false
				}
			}
			return seen
		})
	}
	content, err := common.ReadSource(filepath.Join(args.Dir, pubManifestFile))
	if err != nil {
		fail("read %s: %v", pubManifestFile, err)
		return language.GenerateResult{}
	}
	spec, err := ParsePubspec(content)
	if err != nil {
		fail("%s: %v", pubManifestFile, err)
		return language.GenerateResult{}
	}
	excludes := excludePatterns(args.File)
	var lib, bin, test []string
	for _, group := range []struct {
		root string
		out  *[]string
	}{{"lib", &lib}, {"bin", &bin}, {"test", &test}} {
		files, err := dartFiles(args.Dir, group.root, excludes)
		if err != nil {
			fail("%v", err)
			return language.GenerateResult{}
		}
		*group.out = files
	}
	onDisk := map[string]bool{}
	for _, list := range [][]string{lib, bin, test} {
		for _, f := range list {
			onDisk[f] = true
		}
	}
	genOuts := common.GenruleOutputs(args.File)

	libFiles := make(map[string]bool, len(lib))
	for _, f := range lib {
		libFiles[f] = true
	}

	// scan reads files, the sources one rule ships, and follows their relative
	// URIs. It returns the packages they import and the files outside files
	// that the rule must ship too: genrule outputs and, transitively, any
	// package source they reach, such as a bin/ or tool/ helper. A lib/ file
	// reached from a binary or test comes through the library rule instead.
	scan := func(files []string, isLib, isTest bool) (pkgs, extra []string) {
		seenPkg := map[string]bool{}
		addPkg := func(name string) {
			if !seenPkg[name] {
				seenPkg[name] = true
				pkgs = append(pkgs, name)
			}
		}
		ships := make(map[string]bool, len(files))
		for _, f := range files {
			ships[f] = true
		}
		queue := slices.Clone(files)
		for len(queue) > 0 {
			file := queue[0]
			queue = queue[1:]
			src, err := common.ReadSource(filepath.Join(args.Dir, filepath.FromSlash(file)))
			if err != nil {
				fail("read %s: %v", file, err)
				continue
			}
			dirs, err := ParseDirectives(src)
			if err != nil {
				fail("%s: %v", file, err)
				continue
			}
			for _, d := range dirs {
				switch {
				case strings.HasPrefix(d.URI, "dart:"):
				case strings.HasPrefix(d.URI, "package:"):
					name, _, _ := strings.Cut(strings.TrimPrefix(d.URI, "package:"), "/")
					if name == "" {
						fail("%s: malformed URI %q", file, d.URI)
						continue
					}
					if name == spec.Name {
						if !isLib {
							addPkg(name)
						}
						continue
					}
					if !spec.Deps[name] && !(isTest && spec.DevDeps[name]) {
						where := "dependencies"
						if isTest {
							where = "dependencies or dev_dependencies"
						}
						fail("%s imports package:%s, which %s does not declare; add it to %s", file, name, pubManifestFile, where)
						continue
					}
					addPkg(name)
				case strings.Contains(d.URI, ":"):
					fail("%s: unsupported URI %q; only dart:, package: and relative URIs are supported", file, d.URI)
				default:
					target := path.Join(path.Dir(file), d.URI)
					switch {
					case strings.HasPrefix(target, "../") || target == "..":
						fail("%s: %s %q leaves the package", file, d.Kind, d.URI)
					case ships[target]:
					case !isLib && libFiles[target]:
						addPkg(spec.Name)
					case !onDisk[target] && genOuts[target]:
						ships[target] = true
						extra = append(extra, target)
					case onDisk[target] || isFile(filepath.Join(args.Dir, filepath.FromSlash(target))):
						if pkg := nestedPackage(args.Dir, target); pkg != "" {
							fail("%s: %s %q is in %s, which has its own BUILD file; a pub package is one Bazel package, so remove that BUILD file or move %s into this package", file, d.Kind, d.URI, pkg, target)
							continue
						}
						ships[target] = true
						extra = append(extra, target)
						queue = append(queue, target)
					case d.Kind == "part":
						fail("%s: part %q is not produced by any rule in this BUILD file; hand-write the generator rule", file, d.URI)
					default:
						fail("%s: %s %q does not exist", file, d.Kind, d.URI)
					}
				}
			}
		}
		sort.Strings(pkgs)
		sort.Strings(extra)
		return pkgs, extra
	}

	libKind, testKind := LibraryKind, TestKind
	if spec.Flutter {
		libKind, testKind = FlutterLibraryKind, FlutterTestKind
		bin = nil
	}
	var entries []*entry
	if len(lib) > 0 {
		pkgs, gen := scan(lib, true, false)
		entries = append(entries, &entry{kind: libKind, name: spec.Name, srcs: mergeSorted(lib, gen), imports: pkgs})
	}
	var binSrcs, testSrcs []string
	for _, f := range bin {
		if path.Dir(f) != "bin" {
			binSrcs = append(binSrcs, f)
		}
	}
	for _, f := range test {
		if !isTestFile(f) {
			testSrcs = append(testSrcs, f)
		}
	}
	for _, f := range bin {
		if path.Dir(f) != "bin" {
			continue
		}
		name := strings.TrimSuffix(path.Base(f), ".dart")
		if len(lib) > 0 && name == spec.Name {
			name += "_bin"
		}
		files := append([]string{f}, binSrcs...)
		pkgs, gen := scan(files, false, false)
		entries = append(entries, &entry{kind: BinaryKind, name: name, main: f, srcs: mergeSorted(binSrcs, gen), imports: pkgs})
	}
	for _, f := range test {
		if !isTestFile(f) {
			continue
		}
		name := strings.ReplaceAll(strings.TrimSuffix(strings.TrimPrefix(f, "test/"), ".dart"), "/", "_")
		files := append([]string{f}, testSrcs...)
		pkgs, gen := scan(files, false, true)
		entries = append(entries, &entry{kind: testKind, name: name, main: f, srcs: mergeSorted(testSrcs, gen), imports: pkgs})
	}
	if rep.Failed() {
		return language.GenerateResult{}
	}
	var claims []common.Claimant
	for _, e := range entries {
		claims = append(claims, common.Claimant{Name: e.name, Source: path.Join(args.Rel, e.main), Kind: e.kind})
	}
	if err := common.CheckClaims(args.File, args.OtherGen, claims); err != nil {
		fail("%v", err)
		return language.GenerateResult{}
	}
	result := language.GenerateResult{}
	handwritten := map[string]bool{}
	for _, e := range entries {
		if e.kind == libKind {
			m := rule.NewRule(MetadataKind, MetadataName)
			m.SetAttr("package_name", spec.Name)
			result.Gen = append(result.Gen, m)
			result.Imports = append(result.Imports, nil)
			if name := handwrittenLibrary(args.File, e); name != "" {
				handwritten[name] = true
				continue
			}
		}
		r := rule.NewRule(e.kind, e.name)
		if e.kind == testKind {
			common.SizeSmall(r)
		}
		if e.kind == libKind {
			r.SetAttr("package", ":"+MetadataName)
		} else {
			r.SetAttr("main", e.main)
		}
		if len(e.srcs) > 0 {
			r.SetAttr("srcs", e.srcs)
		}
		result.Gen = append(result.Gen, r)
		result.Imports = append(result.Imports, common.WrapImportSet(e.imports))
	}
	return common.MergeStaleOwned(args.File, result, kinds, func(r *rule.Rule) bool {
		return !(r.Kind() == libKind && handwritten[r.Name()])
	})
}

func handwrittenLibrary(file *rule.File, e *entry) string {
	if file == nil {
		return ""
	}
	for _, r := range file.Rules {
		if r.Kind() != e.kind || r.Name() == e.name {
			continue
		}
		if slices.ContainsFunc(r.AttrStrings("srcs"), func(src string) bool { return slices.Contains(e.srcs, src) }) {
			return r.Name()
		}
	}
	return ""
}

func mergeSorted(a, b []string) []string {
	out := append(append([]string(nil), a...), b...)
	sort.Strings(out)
	return out
}
