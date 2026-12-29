package common

import (
	"cmp"
	"fmt"
	"maps"
	"path"
	"path/filepath"
	"regexp"
	"slices"
	"strings"

	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
)

var scriptTestSuffixes = []string{scriptTestSuffix, ".spec", "_test"}

var runesTest = regexp.MustCompile(`(\.test|\.spec|_test)\.svelte(\.[jt]s)$`)

// Why: a Svelte module must end in .svelte.js or .svelte.ts, so its tests can also have the suffix before that.
func scriptTestName(src string) string { return runesTest.ReplaceAllString(src, ".svelte$1$2") }

func IsScriptTest(src string, exts []string) bool {
	return HasExt(path.Base(src), exts) && IsTestSource(scriptTestName(src), exts, scriptTestSuffixes)
}

const scriptTestSuffix = ".test"

func namedTestScript(src string) bool {
	name := scriptTestName(src)
	return strings.HasSuffix(strings.TrimSuffix(name, path.Ext(name)), scriptTestSuffix)
}

func scriptTestMove(c *config.Config, file string) string {
	name := scriptTestName(file)
	ext := path.Ext(name)
	stem := strings.TrimSuffix(name, ext)
	for _, suffix := range scriptTestSuffixes {
		if before, ok := strings.CutSuffix(stem, suffix); ok {
			stem = before
			break
		}
	}
	target := FreeTarget(c, file, stem+scriptTestSuffix+ext)
	move := "git mv " + file + " " + target
	if snapshot := snapshotOf(file); IsFile(c, snapshot) {
		move += " && git mv " + snapshot + " " + snapshotOf(target)
	}
	return move
}

func snapshotOf(file string) string {
	return path.Join(path.Dir(file), "__snapshots__", path.Base(file)+".snap")
}

type webFamily struct {
	tag    string
	exts   []string
	script bool
}

var webFamilies = []webFamily{
	{tag: "vue", exts: []string{".vue"}},
	{tag: "svelte", exts: []string{".svelte"}},
	{tag: "astro", exts: []string{".astro"}},
	{tag: "mdx", exts: []string{".mdx"}},
	{tag: "ts", exts: []string{".ts", ".tsx", ".mts", ".cts"}, script: true},
	{tag: "js", exts: []string{".js", ".jsx", ".mjs", ".cjs"}, script: true},
	{tag: "ts", exts: declarationSuffixes},
}

func isWebFrameworkKind(kind, suffix string) bool {
	return slices.ContainsFunc(webFamilies, func(f webFamily) bool { return !f.script && kind == f.tag+suffix })
}

func isWebLibrary(kind string) bool {
	return kind == "javascript_library" || kind == "typescript_library" || isWebFrameworkKind(kind, "_library")
}

// Why: a web build bundles its files without checking them, so the pages and style sheets it lists still need a library.
func isWebBuild(kind string) bool { return isWebFrameworkKind(kind, "_build") }

type webName struct {
	plain, tagged, exact string
	family, order        int
}

func (n webName) candidates() []string { return []string{n.plain, n.tagged, n.exact} }

func webFamilyOf(src string) int {
	if HasExt(src, declarationSuffixes) {
		return len(webFamilies) - 1
	}
	return slices.IndexFunc(webFamilies, func(f webFamily) bool { return HasExt(src, f.exts) })
}

func webNameOf(src string) (webName, error) {
	family := webFamilyOf(src)
	if family < 0 {
		return webName{}, fmt.Errorf("naming: %q is no web source", src)
	}
	f := webFamilies[family]
	order := slices.IndexFunc(f.exts, func(ext string) bool { return strings.HasSuffix(src, ext) })
	exact := strings.ReplaceAll(strings.TrimPrefix(f.exts[order], "."), ".", "_")
	if f.script && IsScriptTest(src, f.exts) {
		plain, err := SuffixTestName(scriptTestName(src), f.exts, scriptTestSuffixes)
		stem := strings.TrimSuffix(plain, "_test") + "_"
		return webName{plain, UnitTestName(stem + f.tag), UnitTestName(stem + exact), family, order}, err
	}
	plain, err := Normalize(Stem(src, f.exts))
	return webName{plain, plain + "_" + f.tag, plain + "_" + exact, family, order}, err
}

func WebTargetName(src string) (string, error) {
	name, err := webNameOf(src)
	return name.plain, err
}

type WebNames map[string]string

type webKind struct{ family, order int }

func (n webName) kind() webKind { return webKind{n.family, n.order} }

func NewWebNames(args language.GenerateArgs) WebNames {
	names := make(WebNames)
	sources := make(map[string]webName)
	for _, src := range args.RegularFiles {
		if webFamilyOf(src) < 0 || CompiledFrom(args, src) != "" {
			continue
		}
		if name, err := webNameOf(src); err == nil {
			sources[src] = name
		}
	}
	taken := make(map[string]webKind)
	first := make(map[string]webKind)
	give := func(src, target string) {
		names[src] = target
		name := sources[src]
		if _, ok := taken[target]; !ok {
			taken[target] = name.kind()
		}
		if _, ok := first[name.tagged]; !ok {
			first[name.tagged] = name.kind()
		}
	}
	free := func(holders map[string]webKind, target string, name webName) bool {
		holder, ok := holders[target]
		return !ok || holder == name.kind()
	}
	order := slices.SortedFunc(maps.Keys(sources), func(a, b string) int {
		x, y := sources[a], sources[b]
		return cmp.Or(cmp.Compare(x.family, y.family), cmp.Compare(x.order, y.order), cmp.Compare(a, b))
	})
	written := writtenTargets(args)
	for _, src := range order {
		if i := slices.IndexFunc(sources[src].candidates(), func(target string) bool { return written[src][target] }); i >= 0 {
			give(src, sources[src].candidates()[i])
		}
	}
	for _, src := range order {
		if _, named := names[src]; named {
			continue
		}
		switch name := sources[src]; {
		case free(taken, name.plain, name):
			give(src, name.plain)
		case free(first, name.tagged, name):
			give(src, name.tagged)
		default:
			give(src, name.exact)
		}
	}
	return names
}

func writtenTargets(args language.GenerateArgs) map[string]map[string]bool {
	written := make(map[string]map[string]bool)
	if args.File == nil {
		return written
	}
	for _, r := range args.File.Rules {
		for _, attr := range []string{"srcs", "declaration_srcs"} {
			for _, src := range LocalSources(args.File, r, attr) {
				if written[src] == nil {
					written[src] = make(map[string]bool)
				}
				written[src][r.Name()] = true
			}
		}
	}
	return written
}

func (n WebNames) Of(src string) (string, error) {
	if name, ok := n[src]; ok {
		return name, nil
	}
	return WebTargetName(src)
}

func NamedByDx(args language.GenerateArgs, src, target string) bool {
	name, err := webNameOf(src)
	if err != nil || name.plain == target {
		return err == nil
	}
	if !slices.Contains(name.candidates(), target) || CompiledFrom(args, src) != "" {
		return false
	}
	chosen, err := NewWebNames(args).Of(src)
	return err == nil && chosen == target
}

func CompiledFrom(args language.GenerateArgs, src string) string {
	if !HasExt(src, JSModuleExts) || !generatesFor(args, "typescript") {
		return ""
	}
	i := slices.IndexFunc(args.RegularFiles, func(file string) bool {
		if file == src || ranFile(file) != src && file != sameOutput(src) {
			return false
		}
		head, err := ReadHead(filepath.Join(args.Dir, filepath.FromSlash(file)), qtTranslationHeadBytes)
		return err != nil || !isQtTranslation(head)
	})
	if i < 0 {
		return ""
	}
	return args.RegularFiles[i]
}

func sameOutput(src string) string {
	if stem, ok := strings.CutSuffix(src, ".tsx"); ok {
		return stem + ".ts"
	}
	return ""
}

func (n JSNaming) WithoutCompiled(args language.GenerateArgs, sources []string) []string {
	return slices.DeleteFunc(sources, func(src string) bool {
		from := CompiledFrom(args, src)
		if from == "" {
			return false
		}
		output := "that file"
		if sameOutput(src) == from {
			output = "the same " + ranFile(src)
		}
		file := path.Join(args.Rel, src)
		namesTaken.add(NameTakenNotice{
			Path:     file,
			Language: n.Language,
			Message:  fmt.Sprintf("%s gets no %s: %s compiles to %s; rename or delete one of them", file, n.Kind(JSSource{Test: n.IsTest(src)}), from, output),
		})
		return true
	})
}

func scriptBeside(args language.GenerateArgs, src string) string {
	stem := strings.TrimSuffix(src, path.Ext(src))
	for _, file := range args.RegularFiles {
		if ext := path.Ext(file); strings.TrimSuffix(file, ext) == stem && slices.Contains(JSModuleExts, ext) {
			return file
		}
	}
	return ""
}
