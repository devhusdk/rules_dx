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

func writtenBundle(f *rule.File, kind, name string) bool {
	written := common.ExistingRule(f, FlutterLibraryKind, name)
	return kind == FlutterLibraryKind && written != nil && shipsFiles(written)
}

func isTestFile(file string) bool { return strings.HasSuffix(file, "_test.dart") }

type entry struct {
	kind    string
	name    string
	main    string
	srcs    []string
	imports []common.ImportRef
}

func generateRules(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep common.Reporter) language.GenerateResult {
	fail := func(format string, a ...any) {
		rep.Fail(common.InPackage(args.Rel), "dart: "+args.Rel+": "+format, a...)
	}
	adopt := newAdopter(args, kinds)
	owners := adopt.owners
	rep.Adopt(adopt.adoption(rep))
	hasPubspec := false
	for _, f := range args.RegularFiles {
		if f == pubManifestFile {
			hasPubspec = true
		}
	}
	if !hasPubspec {
		adopt.join("")
		result := common.MergeStaleOwned(args, language.GenerateResult{}, kinds, common.OwnsByName(args, ""), writtenMetadata(args.File)...)
		noticeOrphanMetadata(args, kinds, result.Empty)
		return result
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
	adopt.join(spec.Name)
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
	scan := func(files []string, isLib, isTest bool) (refs []common.ImportRef, extra []string) {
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
						if public := path.Join(libDir, strings.TrimPrefix(d.URI, packageScheme+name+"/")); !isLib || libFiles[public] && !ships[public] {
							refs = append(refs, common.ImportRef{Spec: d.URI, Root: name})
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
					refs = append(refs, common.ImportRef{Spec: d.URI, Root: name})
				case strings.Contains(d.URI, ":"):
					fail("%s: unsupported URI %q; only dart:, package: and relative URIs are supported", file, d.URI)
				default:
					target := path.Join(path.Dir(file), d.URI)
					switch {
					case strings.HasPrefix(target, "../") || target == "..":
						fail("%s: %s %q leaves the package", file, d.Kind, d.URI)
					case ships[target]:
					case libFiles[target] || adopt.inOwnLibrary(target):
						refs = append(refs, common.ImportRef{Spec: path.Join(args.Rel, target), Root: spec.Name})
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
		sort.Strings(extra)
		return refs, extra
	}

	var entries []*entry
	if len(lib) > 0 || writtenBundle(args.File, libKind, spec.Name) {
		srcs := leftForLibrary(owners, lib, spec.Name)
		refs, gen := scan(srcs, true, false)
		entries = append(entries, &entry{kind: libKind, name: spec.Name, srcs: common.UnionStrings(srcs, leftForLibrary(owners, gen, spec.Name)), imports: refs})
	}
	handNamed := handNamedMains(args)
	for _, f := range bin {
		if path.Dir(f) != "bin" {
			continue
		}
		name := strings.TrimSuffix(path.Base(f), ".dart")
		if len(lib) > 0 && name == spec.Name {
			name += binarySuffix
		}
		if handNamed[f] || owners.Unread(BinaryKind, name) {
			continue
		}
		refs, reached := scan([]string{f}, false, false)
		entries = append(entries, &entry{kind: BinaryKind, name: name, main: f, srcs: reached, imports: refs})
	}
	for _, f := range test {
		if !isTestFile(f) {
			continue
		}
		name := strings.ReplaceAll(strings.TrimSuffix(strings.TrimPrefix(f, "test/"), ".dart"), "/", "_")
		if handNamed[f] || owners.Unread(testKind, name) {
			continue
		}
		refs, reached := scan([]string{f}, false, true)
		if spec.Flutter && (spec.Deps[flutterTestPackage] || spec.DevDeps[flutterTestPackage]) {
			refs = append(refs, common.ImportRef{Spec: packageScheme + flutterTestPackage + "/", Root: flutterTestPackage})
		}
		entries = append(entries, &entry{kind: testKind, name: name, main: f, srcs: reached, imports: refs})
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
	owns := func(r *rule.Rule) bool {
		return r.Kind() != MetadataKind && (r.Name() == spec.Name || generatedProgram(args, r) || !hasSource(args, r))
	}
	left := common.WithoutStale(args, kinds, owns)
	if checkErr := common.CheckClaims(left.File, args.OtherGen, common.YieldClaims(left, languageName, claims)); checkErr != nil {
		fail("%v", checkErr)
		return language.GenerateResult{}
	}
	result := language.GenerateResult{}
	flutter := &flutterPackage{args: args, spec: spec, generated: genOuts, owners: owners, fail: rep.Fail}
	var library *rule.Rule
	declared := false
	for _, e := range entries {
		if yielded[e] {
			continue
		}
		emptyLibrary := e.kind == libKind && len(e.srcs) == 0 && !writtenBundle(args.File, e.kind, e.name)
		if emptyLibrary && common.ExistingRule(args.File, MetadataKind, MetadataName) == nil {
			continue
		}
		inPackage := e.kind == libKind || e.kind == FlutterTestKind && !namesApp(args.File, e.name)
		if inPackage && !declared {
			result.Gen = append(result.Gen, newMetadata(spec.Name))
			result.Imports = append(result.Imports, nil)
			declared = true
		}
		if emptyLibrary {
			continue
		}
		r := rule.NewRule(e.kind, e.name)
		if inPackage {
			r.SetAttr("package", ":"+MetadataName)
		}
		if e.kind != libKind {
			r.SetAttr("main", e.main)
		}
		if len(e.srcs) > 0 {
			r.SetAttr("srcs", e.srcs)
		}
		if spec.Flutter && e.kind == libKind {
			library = r
			e.imports = append(e.imports, iconRefs(spec)...)
		}
		result.Gen = append(result.Gen, r)
		result.Imports = append(result.Imports, wrapRefs(e.imports))
	}
	if spec.Flutter {
		flutter.bundle(library)
		flutter.app(declared && libFiles[applicationMain], library, func() []common.ImportRef {
			refs, _ := scan([]string{applicationMain}, false, false)
			return refs
		})
		result.Gen, result.Imports, result.Empty = append(result.Gen, flutter.result.Gen...), append(result.Imports, flutter.result.Imports...), append(result.Empty, flutter.result.Empty...)
	}
	noticeUnreached(left, kinds, entries, yielded, adopt.refused, slices.DeleteFunc(slices.Concat(bin, test), func(file string) bool { return adopt.placed[file] || handNamed[file] }))
	return common.MergeStaleOwned(args, result, kinds, owns, writtenMetadata(args.File)...)
}

func noticeUnreached(args language.GenerateArgs, kinds map[string]rule.KindInfo, entries []*entry, yielded map[*entry]bool, refused map[string]string, files []string) {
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
		if target := refused[file]; target != "" {
			cause = target + " needs it, and dx leaves the srcs of that target as written; add it there"
		} else if program := stranded[file]; program != "" {
			cause = fmt.Sprintf("only %s imports it, and that gets no target", program)
		}
		common.NoticeSkippedFile(path.Join(args.Rel, file), "is in no target: "+cause)
	}
}

func namesApp(file *rule.File, name string) bool {
	existing := common.ExistingRule(file, FlutterTestKind, name)
	return existing != nil && existing.Attr("app") != nil
}

func noticeOrphanMetadata(args language.GenerateArgs, kinds map[string]rule.KindInfo, removed []*rule.Rule) {
	metadata := common.ExistingRule(args.File, MetadataKind, MetadataName)
	if metadata == nil || metadata.ShouldKeep() || !common.NewEntries(args, kinds).Unedited(metadata) || common.IsFile(args.Config, path.Join(args.Rel, pubManifestFile)) ||
		slices.ContainsFunc(removed, func(r *rule.Rule) bool { return r.Kind() == MetadataKind && r.Name() == MetadataName }) {
		return
	}
	if files, err := dartFiles(args, "."); err == nil && len(files) == 0 {
		return
	}
	common.NoticeStays(args.File, metadata, path.Join(args.Rel, pubManifestFile)+" does not exist")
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
