package python

import (
	"path"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/devhusdk/rules_dx/gazelle/common"
)

const packageEntry = "main.py"

type program struct {
	src, binary, library string
	runs                 bool
}

type packagePrograms struct {
	args      language.GenerateArgs
	inPackage func(src string) bool
	files     map[string]program
}

func isProgram(src string, module Module) bool {
	if !mayBeProgram(src) {
		return false
	}
	base := path.Base(src)
	return base == packageEntry || (base == "__main__.py" || module.RunsMain) && !slices.ContainsFunc(module.Imports, func(imp Import) bool {
		return imp.Level > 0 && !imp.Optional
	})
}

func mayBeProgram(src string) bool {
	return strings.HasSuffix(src, ".py") && !IsTestFile(src) && !IsConftest(src) && path.Base(src) != "__init__.py"
}

func (w packagePrograms) binaryName(src, library string) (string, error) {
	if src == packageEntry || !w.inPackage(src) {
		return common.BinaryName(library), nil
	}
	name, err := TargetName(src)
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
		if p.binary != r.Name() || !w.wrote(r) {
			return false
		}
		return p.runs || r.Attr("imports") != nil && common.UntouchedBinary(w.args, pythonKinds, r)
	}
}

func (w packagePrograms) stale(r *rule.Rule) bool {
	return w.wrote(r) && common.UntouchedBinary(w.args, pythonKinds, r) && !common.HasOwnMain(w.args, pythonKinds, r, w.by(r))
}

func (w packagePrograms) wrote(r *rule.Rule) bool {
	mains, deps := common.BinaryMain(w.args.File, r), r.AttrStrings("deps")
	if len(mains) != 1 || len(deps) != 1 {
		return false
	}
	src := mains[0]
	library, local := strings.CutPrefix(deps[0], ":")
	if !local || !w.libraryOf(src, library) {
		return false
	}
	stem, stemErr := TargetName(src)
	binary, err := w.binaryName(src, library)
	return stemErr == nil && r.Name() == common.BinaryName(stem) || err == nil && r.Name() == binary
}

func (w packagePrograms) libraryOf(src, library string) bool {
	if w.files[src].library == library {
		return true
	}
	if i := slices.IndexFunc(w.args.File.Rules, func(r *rule.Rule) bool { return r.Name() == library }); i >= 0 {
		r := w.args.File.Rules[i]
		return r.Kind() == libraryKind && slices.Contains(common.LocalSources(w.args.File, r, "srcs"), src)
	}
	for _, p := range w.files {
		if p.library == library {
			return false
		}
	}
	return true
}
