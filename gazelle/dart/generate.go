package dart

import (
	"fmt"
	"io/fs"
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

func dartFiles(args language.GenerateArgs, root string) ([]string, error) {
	var out []string
	err := common.WalkFollow(os.DirFS(args.Dir), root, func(child string, isDir bool) error {
		switch {
		case common.Excluded(args.Config, path.Join(args.Rel, child)):
			if isDir {
				return fs.SkipDir
			}
		case !isDir:
			if strings.HasSuffix(child, ".dart") {
				out = append(out, child)
			}
		case strings.HasPrefix(path.Base(child), "."):
			return fs.SkipDir
		case common.HasBuildFile(args.Config, path.Join(args.Rel, child)):
			return &nestedBuildError{rel: child}
		}
		return nil
	})
	sort.Strings(out)
	return out, err
}

func nestedPackage(args language.GenerateArgs, rel string) string {
	for d := path.Dir(rel); d != "."; d = path.Dir(d) {
		if common.HasBuildFile(args.Config, path.Join(args.Rel, d)) {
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

type entry struct {
	kind    string
	name    string
	main    string
	srcs    []string
	imports []string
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
		return common.MergeStaleOwned(args, language.GenerateResult{}, kinds, common.OwnsByName(args, ""), writtenMetadata(args.File)...)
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
	var lib, bin, test []string
	for _, group := range []struct {
		root string
		out  *[]string
	}{{"lib", &lib}, {"bin", &bin}, {"test", &test}} {
		files, dartErr := dartFiles(args, group.root)
		if dartErr != nil {
			fail("%v", dartErr)
			return language.GenerateResult{}
		}
		*group.out = common.Placeable(args, kinds, files)
	}
	onDisk := map[string]bool{}
	for _, list := range [][]string{lib, bin, test} {
		for _, f := range list {
			onDisk[f] = true
		}
	}
	var genOuts map[string]bool
	if args.File != nil {
		genOuts = common.RuleOutputs(args.File.Rules...)
	}

	libFiles := make(map[string]bool, len(lib))
	for _, f := range lib {
		libFiles[f] = true
	}

	libKind, testKind := LibraryKind, TestKind
	if spec.Flutter {
		libKind, testKind = FlutterLibraryKind, FlutterTestKind
		bin = nil
	}
	owners := common.FileOwners(args, kinds)
	helperLibrary := func(file string) string {
		names, _ := owners.Names(file, libKind)
		names = slices.DeleteFunc(names, func(name string) bool { return name == spec.Name })
		if len(names) == 0 {
			return ""
		}
		return names[0]
	}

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
			src, readErr := common.ReadSource(filepath.Join(args.Dir, filepath.FromSlash(file)))
			if readErr != nil {
				fail("read %s: %v", file, readErr)
				continue
			}
			dirs, readErr := ParseDirectives(src)
			if readErr != nil {
				fail("%s: %v", file, readErr)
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
					case !isLib && helperLibrary(target) != "":
						addPkg(":" + helperLibrary(target))
					case !onDisk[target] && genOuts[target]:
						ships[target] = true
						extra = append(extra, target)
					case onDisk[target] || common.IsFile(args.Config, path.Join(args.Rel, target)):
						if pkg := nestedPackage(args, target); pkg != "" {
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

	var entries []*entry
	var splits map[string]bool
	covered := false
	if len(lib) > 0 {
		srcs := lib
		if _, elsewhere := splitLibraries(owners, lib, libKind, spec.Name); !elsewhere {
			srcs = owners.Left(lib, libKind, spec.Name)
		}
		pkgs, gen := scan(srcs, true, false)
		splits, covered = splitLibraries(owners, common.UnionStrings(lib, gen), libKind, spec.Name)
		entries = append(entries, &entry{kind: libKind, name: spec.Name, srcs: common.UnionStrings(srcs, gen), imports: pkgs})
	}
	for _, f := range bin {
		if path.Dir(f) != "bin" {
			continue
		}
		name := strings.TrimSuffix(path.Base(f), ".dart")
		if len(lib) > 0 && name == spec.Name {
			name += "_bin"
		}
		pkgs, reached := scan([]string{f}, false, false)
		entries = append(entries, &entry{kind: BinaryKind, name: name, main: f, srcs: reached, imports: pkgs})
	}
	for _, f := range test {
		if !isTestFile(f) {
			continue
		}
		name := strings.ReplaceAll(strings.TrimSuffix(strings.TrimPrefix(f, "test/"), ".dart"), "/", "_")
		pkgs, reached := scan([]string{f}, false, true)
		entries = append(entries, &entry{kind: testKind, name: name, main: f, srcs: reached, imports: pkgs})
	}
	if rep.Failed() {
		return language.GenerateResult{}
	}
	var claims []common.Claimant
	yielded := make(map[*entry]bool)
	for _, e := range entries {
		claim := common.Claimant{Name: e.name, Source: path.Join(args.Rel, e.main), Kind: e.kind}
		if e.kind == BinaryKind {
			claim.Holder = common.RunsOther(args, e.kind, e.name, e.main)
			claim.Sole = true
			claim.Yield = func() { yielded[e] = true }
		}
		claims = append(claims, claim)
	}
	helpers, _ := splitLibraries(owners, slices.Concat(bin, test), libKind, spec.Name)
	owns := func(r *rule.Rule) bool {
		return r.Kind() != MetadataKind && !(r.Kind() == libKind && (splits[r.Name()] || helpers[r.Name()]))
	}
	left := common.WithoutStale(args, kinds, owns)
	if checkErr := common.CheckClaims(left.File, args.OtherGen, common.YieldClaims(left, languageName, claims)); checkErr != nil {
		fail("%v", checkErr)
		return language.GenerateResult{}
	}
	result := language.GenerateResult{}
	for _, e := range entries {
		if yielded[e] {
			continue
		}
		if e.kind == libKind {
			result.Gen = append(result.Gen, newMetadata(spec.Name))
			result.Imports = append(result.Imports, nil)
			if covered {
				continue
			}
		}
		r := rule.NewRule(e.kind, e.name)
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
	noticeUnreached(left, kinds, entries, yielded, slices.Concat(bin, test))
	return common.MergeStaleOwned(args, result, kinds, owns, writtenMetadata(args.File)...)
}

func noticeUnreached(args language.GenerateArgs, kinds map[string]rule.KindInfo, entries []*entry, yielded map[*entry]bool, files []string) {
	placed := make(map[string]bool)
	stranded := make(map[string]string)
	for _, e := range entries {
		placed[e.main] = true
		if yielded[e] {
			for _, src := range e.srcs {
				stranded[src] = e.main
			}
			continue
		}
		for _, src := range e.srcs {
			placed[src] = true
		}
	}
	rewritten := func(o common.Owner) bool {
		r := common.ExistingRule(args.File, o.Kind, o.Name)
		if r == nil {
			return o.Ours()
		}
		return !r.ShouldKeep() && slices.ContainsFunc(entries, func(e *entry) bool {
			return !yielded[e] && e.main != "" && e.kind == o.Kind && slices.Contains(common.LocalSources(args.File, r, "main"), e.main)
		})
	}
	owners := common.FileOwners(args, kinds)
	for _, file := range files {
		if placed[file] || slices.ContainsFunc(owners.Of(file), func(o common.Owner) bool { return !rewritten(o) }) {
			continue
		}
		cause := "no program, test or library of this package imports it; import it or delete it"
		if program := stranded[file]; program != "" {
			cause = fmt.Sprintf("only %s imports it, and that gets no target", program)
		}
		common.NoticeSkippedFile(path.Join(args.Rel, file), "is in no target: "+cause)
	}
}

func newMetadata(name string) *rule.Rule {
	m := rule.NewRule(MetadataKind, MetadataName)
	m.SetAttr("package_name", name)
	return m
}

func writtenMetadata(file *rule.File) []*rule.Rule {
	existing := common.ExistingRule(file, MetadataKind, MetadataName)
	if existing == nil {
		return nil
	}
	return []*rule.Rule{newMetadata(existing.AttrString("package_name"))}
}

func splitLibraries(owners *common.Owners, files []string, kind, conventional string) (others map[string]bool, held bool) {
	others, held = make(map[string]bool), owners.Unread(kind, conventional)
	for _, file := range files {
		names, unnamed := owners.Names(file, kind)
		held = held || unnamed
		for _, name := range names {
			others[name] = true
		}
	}
	own := others[conventional]
	delete(others, conventional)
	return others, !own && (held || len(others) > 0)
}
