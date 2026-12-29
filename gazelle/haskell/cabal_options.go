package haskell

import (
	"path"
	"regexp"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/buildtools/build"
)

const optionsAttr = "ghcopts"

var (
	optionRe     = regexp.MustCompile(`"([^"]*)"|\S+`)
	linkOptionRe = regexp.MustCompile(`^-(threaded$|rtsopts(=|$)|with-rtsopts=)`)
	codeOptionRe = regexp.MustCompile(`^-[Xf]`)
	warningRe    = regexp.MustCompile(`^-f(no-)?warn-`)
)

type cabalComponent struct {
	library bool
	test    bool
	dirs    []string
	mains   []string
	modules []string
	options []string
}

func cabalComponents(dir string, fields []cabalField) []cabalComponent {
	var components []cabalComponent
	shared := make(map[string][]cabalField)
	for len(fields) > 0 {
		first := fields[0]
		end := slices.IndexFunc(fields, func(f cabalField) bool { return f.section != first.section })
		if end < 0 {
			end = len(fields)
		}
		own := withImports(fields[:end], shared)
		fields = fields[end:]
		switch first.kind {
		case "common":
			shared[first.title] = own
		case "library", "executable", "test-suite", "benchmark", "foreign-library":
			components = append(components, newComponent(dir, first.kind, own))
		}
	}
	return components
}

func withImports(fields []cabalField, shared map[string][]cabalField) []cabalField {
	var out []cabalField
	for _, field := range fields {
		switch {
		case field.conditional:
		case field.name == "import":
			for _, name := range listed(field.value) {
				out = append(out, shared[name]...)
			}
		default:
			out = append(out, field)
		}
	}
	return out
}

func words(value string) []string {
	var out []string
	for _, m := range optionRe.FindAllStringSubmatch(value, -1) {
		if strings.HasPrefix(m[0], `"`) {
			out = append(out, m[1])
		} else {
			out = append(out, m[0])
		}
	}
	return out
}

func newComponent(dir, kind string, fields []cabalField) cabalComponent {
	component := cabalComponent{library: kind == "library", test: kind == "test-suite"}
	var extensions, options []string
	for _, field := range fields {
		switch field.name {
		case "type":
			component.test = component.test && strings.EqualFold(strings.TrimSpace(field.value), "exitcode-stdio-1.0")
		case "hs-source-dirs":
			for _, name := range listed(field.value) {
				component.dirs = append(component.dirs, sourceDir(dir, name))
			}
		case "main-is":
			component.mains = append(component.mains, path.Clean(strings.TrimSpace(field.value)))
		case "exposed-modules", "other-modules":
			component.modules = append(component.modules, listed(field.value)...)
		case "default-extensions":
			for _, name := range listed(field.value) {
				extensions = append(extensions, "-X"+name)
			}
		case "cpp-options":
			for _, option := range words(field.value) {
				options = append(options, "-optP"+option)
			}
		case "ghc-options":
			for _, option := range words(field.value) {
				if linkOptionRe.MatchString(option) || codeOptionRe.MatchString(option) && !warningRe.MatchString(option) {
					options = append(options, option)
				}
			}
		}
	}
	if len(component.dirs) == 0 {
		component.dirs = []string{dir}
	}
	component.options = slices.Concat(extensions, options)
	return component
}

func sourceDir(dir, name string) string {
	if joined := path.Join(dir, name); joined != "." {
		return joined
	}
	return ""
}

func listed(value string) []string {
	return strings.FieldsFunc(value, func(r rune) bool { return strings.ContainsRune(", \t\r\n", r) })
}

func (p cabalPackage) componentOf(file string) *cabalComponent {
	var best *cabalComponent
	bestRank := []int{-1}
	for i := range p.components {
		component := &p.components[i]
		for _, dir := range component.dirs {
			inside := file
			if dir != "" {
				below, ok := strings.CutPrefix(file, dir+"/")
				if !ok {
					continue
				}
				inside = below
			}
			module := strings.ReplaceAll(strings.TrimSuffix(inside, path.Ext(inside)), "/", ".")
			rank := []int{0, len(dir), 0}
			if slices.Contains(component.mains, inside) || slices.Contains(component.modules, module) {
				rank[0] = 1
			}
			if component.library {
				rank[2] = 1
			}
			if slices.Compare(rank, bestRank) > 0 {
				best, bestRank = component, rank
			}
		}
	}
	return best
}

func (p cabalPackage) testMain(file string) bool {
	return slices.ContainsFunc(p.components, func(component cabalComponent) bool {
		return component.test && slices.ContainsFunc(component.dirs, func(dir string) bool {
			return slices.ContainsFunc(component.mains, func(main string) bool { return path.Join(dir, main) == file })
		})
	})
}

func setCabalOptions(args language.GenerateArgs, gen []*rule.Rule) {
	pkg := nearestPackage(args.Config, args.Rel)
	for _, r := range gen {
		if r.Kind() != LibraryKind && r.Kind() != BinaryKind && r.Kind() != TestKind {
			continue
		}
		var options []string
		for _, src := range r.AttrStrings("srcs") {
			component := pkg.componentOf(path.Join(args.Rel, src))
			if component == nil {
				continue
			}
			for _, option := range component.options {
				if !slices.Contains(options, option) && (r.Kind() != LibraryKind || !linkOptionRe.MatchString(option)) {
					options = append(options, option)
				}
			}
		}
		if len(options) > 0 {
			r.SetAttr(optionsAttr, options)
		}
	}
}

func fromCabalOptions(args language.GenerateArgs, _ *rule.Rule, value build.Expr) bool {
	written, ok := value.(*build.ListExpr)
	if !ok {
		return false
	}
	components := nearestPackage(args.Config, args.Rel).components
	return !slices.ContainsFunc(written.List, func(item build.Expr) bool {
		option, text := item.(*build.StringExpr)
		return !text || !slices.ContainsFunc(components, func(c cabalComponent) bool { return slices.Contains(c.options, option.Value) })
	})
}
