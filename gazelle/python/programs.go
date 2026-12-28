package python

import (
	"cmp"
	"path"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/devhusdk/rules_dx/gazelle/common"
)

const (
	packageEntry = "main.py"
	moduleEntry  = "__main__.py"
)

type program struct {
	src, binary, library string
	runs, asModule       bool
	tied                 error
	settings             []string
}

type packagePrograms struct {
	args      language.GenerateArgs
	inPackage func(src string) bool
	files     map[string]program
}

func programOf(src string, module Module, inPackage bool) program {
	if !mayBeProgram(src) {
		return program{}
	}
	relative := slices.ContainsFunc(module.Imports, func(imp Import) bool {
		return imp.Level > 0 && !imp.Optional
	})
	var runs, entry bool
	switch path.Base(src) {
	case packageEntry:
		runs, entry = module.RunsCode, true
	case moduleEntry:
		runs, entry = true, true
	default:
		runs = module.RunsMain
	}
	asModule := runs && relative && entry && inPackage
	return program{src: src, runs: runs && (!relative || asModule), asModule: asModule, settings: module.DjangoSettings}
}

func mayBeProgram(src string) bool {
	return strings.HasSuffix(src, ".py") && !IsTestFile(src) && !IsConftest(src) && path.Base(src) != "__init__.py"
}

func (w packagePrograms) binaryName(src, library string) (string, error) {
	if src == packageEntry || !w.inPackage(src) {
		return common.BinaryName(library), nil
	}
	name, err := sourceTargetName(src)
	return common.BinaryName(name), err
}

func (w packagePrograms) claim(library string, candidates []program) ([]program, error) {
	var programs []program
	for _, p := range candidates {
		binary, err := w.binaryName(p.src, library)
		if err != nil {
			return nil, err
		}
		p.binary, p.library = binary, library
		switch {
		case !p.runs:
			w.files[p.src] = p
		case p.src == packageEntry:
			programs = slices.Insert(programs, 0, p)
		default:
			programs = append(programs, p)
		}
	}
	for _, p := range programs {
		if !w.claimed(p.binary) {
			w.files[p.src] = p
		}
	}
	return programs, nil
}

func (w packagePrograms) claimed(binary string) bool {
	for _, p := range w.files {
		if p.runs && p.binary == binary {
			return true
		}
	}
	return false
}

func (w packagePrograms) by(r *rule.Rule) func(src string) bool {
	return func(src string) bool {
		p, onDisk := w.files[src]
		if !onDisk {
			return mayBeProgram(src)
		}
		deps := r.AttrStrings("deps")
		if !p.runs || p.binary != r.Name() || len(deps) != 1 {
			return false
		}
		library, local := common.SiblingName(w.args.Config, w.args.Rel, deps[0])
		return local && w.libraryOf(src, library)
	}
}

func (w packagePrograms) libraryOf(src, library string) bool {
	if w.files[src].library == library {
		return true
	}
	if slices.ContainsFunc(w.args.File.Rules, func(r *rule.Rule) bool { return r.Name() == library }) {
		names, _ := common.FileOwners(w.args, pythonKinds).Names(src, libraryKind)
		return slices.Contains(names, library)
	}
	for _, p := range w.files {
		if p.library == library {
			return false
		}
	}
	return true
}

func (w packagePrograms) libraryFor(owners *common.Owners, src string, names []string, conventional string) (string, error) {
	if w.args.File != nil {
		for _, r := range w.args.File.Rules {
			if r.Kind() != binaryKind || !slices.Contains(common.BinaryMain(w.args.File, r), src) {
				continue
			}
			for _, dep := range r.AttrStrings("deps") {
				if library, local := common.SiblingName(w.args.Config, w.args.Rel, dep); local && slices.Contains(names, library) {
					return library, nil
				}
			}
		}
	}
	library, err := owners.Choose([]string{src}, libraryKind, conventional)
	return cmp.Or(library, names[0]), err
}
