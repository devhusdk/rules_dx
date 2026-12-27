package common

import (
	"fmt"
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/bazelbuild/bazel-gazelle/language"
)

var ScriptTestSuffixes = []string{".test", ".spec", "_test"}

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
	plain, tagged string
	family        int
}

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
	if f.script && IsTestSource(src, f.exts, ScriptTestSuffixes) {
		plain, err := SuffixTestName(src, f.exts, ScriptTestSuffixes)
		return webName{plain, UnitTestName(strings.TrimSuffix(plain, "_test") + "_" + f.tag), family}, err
	}
	plain, err := Normalize(Stem(src, f.exts))
	return webName{plain, plain + "_" + f.tag, family}, err
}

func WebTargetName(src string) (string, error) {
	name, err := webNameOf(src)
	return name.plain, err
}

type WebNames struct {
	holder map[string]int
}

func NewWebNames(args language.GenerateArgs) WebNames {
	names := WebNames{holder: make(map[string]int)}
	sources := make(map[string]webName)
	for _, src := range args.RegularFiles {
		if webFamilyOf(src) < 0 || CompiledFrom(args, src) != "" {
			continue
		}
		if name, err := webNameOf(src); err == nil {
			sources[src] = name
		}
	}
	held := make(map[string]bool)
	tagged := make(map[webName]bool)
	if args.File != nil {
		for _, r := range args.File.Rules {
			for _, attr := range []string{"srcs", "declaration_srcs"} {
				for _, src := range LocalSources(args.File, r, attr) {
					switch name, ok := sources[src]; {
					case !ok:
					case name.plain == r.Name():
						names.holder[name.plain], held[name.plain] = name.family, true
					case name.tagged == r.Name():
						tagged[name] = true
					}
				}
			}
		}
	}
	for _, name := range sources {
		if held[name.plain] || tagged[name] {
			continue
		}
		if first, ok := names.holder[name.plain]; !ok || name.family < first {
			names.holder[name.plain] = name.family
		}
	}
	return names
}

func (n WebNames) Of(src string) (string, error) {
	name, err := webNameOf(src)
	if holder, ok := n.holder[name.plain]; err == nil && (!ok || holder != name.family) {
		return name.tagged, nil
	}
	return name.plain, err
}

func NamedByDx(args language.GenerateArgs, src, target string) bool {
	name, err := webNameOf(src)
	if err != nil || name.plain == target {
		return err == nil
	}
	if name.tagged != target || CompiledFrom(args, src) != "" {
		return false
	}
	chosen, err := NewWebNames(args).Of(src)
	return err == nil && chosen == target
}

func CompiledFrom(args language.GenerateArgs, src string) string {
	if !HasExt(src, JSModuleExts) || args.Config != nil && len(args.Config.Langs) > 0 && !slices.Contains(args.Config.Langs, "typescript") {
		return ""
	}
	i := slices.IndexFunc(args.RegularFiles, func(file string) bool {
		if file == src || ranFile(file) != src {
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

func NoteCompiled(args language.GenerateArgs, languageName, kind, src, from string) {
	namesTaken.add(NameTakenNotice{
		Path:     path.Join(args.Rel, src),
		Language: languageName,
		Message:  fmt.Sprintf("%s gets no %s: %s compiles to that file; rename or delete one of them", path.Join(args.Rel, src), kind, from),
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
