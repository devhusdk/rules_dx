package erlang

import (
	"path"
	"regexp"
	"slices"
	"strings"
	"sync"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/devhusdk/rules_dx/gazelle/common"
)

var (
	computedCall    = regexp.MustCompile(`\b[A-Z_][\w@]*\s*:\s*[a-zA-Z?]|\bapply\s*\(|\b(?:list|binary)_to_(?:existing_)?atom\b|\bcode\s*:|\binclude(?:_lib)?\s*\(\s*\?`)
	macroCall       = regexp.MustCompile(`\?([\w@]+)\s*:`)
	macroDefinition = regexp.MustCompile(`-\s*define\s*\(\s*([\w@]+)`)
	atom            = regexp.MustCompile(`\b[a-z][\w@]*`)
)

func callsComputed(content []byte) bool {
	defined := []string{"MODULE"}
	for _, match := range macroDefinition.FindAllSubmatch(content, -1) {
		defined = append(defined, string(match[1]))
	}
	return computedCall.Match(content) || slices.ContainsFunc(macroCall.FindAllSubmatch(content, -1), func(match [][]byte) bool {
		return !slices.Contains(defined, string(match[1]))
	})
}

func definedModule(file string) string {
	return strings.TrimSuffix(path.Base(file), path.Ext(file))
}

func adoption(args language.GenerateArgs, rep common.Reporter) common.Adoption {
	options := sync.OnceValues(func() (macros, error) { return buildMacros(args) })
	sources := newReader(args.Dir)
	scan := func(kind, file string, own headerLookup) (Refs, map[string]bool, error) {
		build, err := options()
		if err != nil {
			return Refs{}, nil, err
		}
		if kind == AppKind {
			return sources.scanApp([]string{file}, own, build)
		}
		refs, err := sources.scan([]string{file}, own, build.with(testMacro, on))
		return refs, nil, err
	}
	return common.Adoption{
		Kinds:  kinds(),
		Judged: []string{"app", "app_description", "app_env", "app_module", "app_name", "app_version", "extra_apps", "nifs"},
		Read: func(r *rule.Rule, files []common.SourceFile) common.SourceImports {
			if r.Kind() == NifKind {
				return common.SourceImports{Partial: true}
			}
			var names []string
			for _, file := range files {
				names = append(names, file.Name)
			}
			headers := ownHeaders(names)
			provided := testedApps(args, r)
			required := make(map[string]bool)
			out := common.ReadNames(files, func(file common.SourceFile) common.SourceNames {
				all := ParseRefs(file.Content)
				refs, testOnly, err := scan(r.Kind(), file.Name, headers)
				if err != nil {
					rep.Fail(common.InPackage(args.Rel), "erlang: %s: %v", args.Rel, err)
					return common.SourceNames{Partial: true}
				}
				ext := path.Ext(file.Name)
				out := common.SourceNames{Partial: ext != ".erl" && ext != ".hrl" || callsComputed(file.Content)}
				if ext != ".hrl" {
					out.Declares = []string{definedModule(file.Name)}
				}
				for _, include := range all.Includes {
					out.Partial = out.Partial || len(headers(file.Name, include)) == 0
				}
				for _, name := range atom.FindAllString(string(file.Content), -1) {
					out.Mentioned = append(out.Mentioned, appImport(name))
				}
				for _, app := range includedApps(refs.IncludeLibs) {
					if !IsOTPApp(app) && !slices.Contains(provided, app) {
						out.Imports = append(out.Imports, appImport(app))
						required[appImport(app)] = true
					}
				}
				out.Mentioned = append(out.Mentioned, all.Modules...)
				if r.Kind() == TestKind {
					return out
				}
				for _, module := range refs.Modules {
					if !IsStdLib(module) {
						out.Imports = append(out.Imports, module)
						required[module] = required[module] || !testOnly[module]
					}
				}
				return out
			})
			names, _ = common.UnwrapImportSet(out.Imports)
			var refs []common.ImportRef
			for _, name := range names {
				refs = append(refs, common.ImportRef{Spec: name, Root: name, Optional: !required[name]})
			}
			out.Imports = common.WrapRefImportSet(refs)
			return out
		},
	}
}

func testedApps(args language.GenerateArgs, r *rule.Rule) []string {
	if r.Kind() == AppKind {
		return []string{appName(r)}
	}
	app := common.ExistingRule(args.File, AppKind, testedBy(args, r))
	if app == nil {
		return []string{testedBy(args, r)}
	}
	return []string{appName(app)}
}

func ruleNames(file *rule.File, kind string) []string {
	var names []string
	if file != nil {
		for _, r := range file.Rules {
			if r.Kind() == kind {
				names = append(names, r.Name())
			}
		}
	}
	return names
}

func notHeld(owners *common.Owners, kind string, files, names []string) []string {
	return slices.DeleteFunc(slices.Clone(files), func(file string) bool {
		holders, _ := owners.Names(file, kind)
		return len(holders) > 0 && !slices.ContainsFunc(holders, func(holder string) bool { return slices.Contains(names, holder) })
	})
}

func withoutHeld(owners *common.Owners, files, names []string) []string {
	return slices.DeleteFunc(slices.Clone(files), func(file string) bool {
		holders, _ := owners.Names(file, NifKind)
		return slices.ContainsFunc(holders, func(holder string) bool { return slices.Contains(names, holder) })
	})
}

func writtenNifs(args language.GenerateArgs, srcs []string, renames bool) []string {
	var names []string
	if args.File != nil {
		for _, r := range args.File.Rules {
			held := common.LocalSources(args.File, r, "srcs")
			holds := func(src string) bool { return slices.Contains(held, src) }
			if r.Kind() == NifKind && slices.ContainsFunc(srcs, holds) && !(renames && common.AllMatch(srcs, holds)) {
				names = append(names, r.Name())
			}
		}
	}
	return names
}
