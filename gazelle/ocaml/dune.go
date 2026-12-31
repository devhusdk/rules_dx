package ocaml

import (
	"cmp"
	_ "embed"
	"encoding/json"
	"maps"
	"path"
	"path/filepath"
	"slices"
	"strconv"
	"strings"
	"sync"

	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/ocaml/syntax"
)

const (
	duneFile         = "dune"
	ocamlSyntaxStart = "(*"
	everyModule      = ":standard"
	ocamlVersion     = "%{ocaml_version}"
	duneProfile      = "%{profile}"
	defaultProfile   = "dev"
	testAlias        = "runtest"
	notInstalled     = "-"
)

var programExts = []string{".exe", ".bc"}

//go:embed pins.json
var pinsText []byte

var compilerVersion = sync.OnceValue(func() []int {
	var pins struct {
		Archives map[string]struct{ Version string }
	}
	if err := json.Unmarshal(pinsText, &pins); err != nil {
		panic("pins.json: " + err.Error())
	}
	version, _ := parseVersion(pins.Archives["dx_ocaml_src"].Version)
	return version
})

type dunePackage struct {
	programs  map[string]string
	modules   [][]sexp
	copies    map[string]string
	libraries []duneLibrary
	made      map[string]string
	passes    []pass
}

type duneLibrary struct {
	name    string
	modules []sexp
}

func readDune(args language.GenerateArgs, rep common.Reporter) *dunePackage {
	if !slices.Contains(args.RegularFiles, duneFile) {
		return nil
	}
	stanzas, ok := duneStanzas(args, rep, duneFile, nil)
	if !ok {
		return nil
	}
	dune := &dunePackage{programs: make(map[string]string), copies: make(map[string]string), made: make(map[string]string)}
	copied := make(map[string]int)
	joined := false
	checked, installed := make(map[string]bool), make(map[string]bool)
	for _, stanza := range stanzas {
		kind := ""
		switch stanza.head() {
		case "library":
			dune.libraries = append(dune.libraries, duneLibrary{stanza.wrapper(), stanza.modules()})
		case "executable", "executables":
			kind = BinaryKind
		case "test", "tests":
			kind = TestKind
		case "include_subdirs":
			joined = !slices.Equal(atoms(stanza.list[1:]), []string{"no"})
			continue
		case "alias":
			stanza.addChecked(checked)
			continue
		case "rule":
			dune.makes(stanza)
			stanza.addChecked(checked)
			if source, target := copyRule(stanza); target != "" && stanza.enabled() {
				dune.copies[target] = source
				copied[target]++
			}
			continue
		default:
			continue
		}
		modules := stanza.modules()
		if !stanza.enabled() {
			modules = []sexp{}
		}
		dune.modules = append(dune.modules, modules)
		dune.passes = append(dune.passes, pass{modules, stanza.ppx(), stanza.opens()})
		if kind == "" || !stanza.enabled() {
			continue
		}
		public := stanza.atomsOf("public_name", "public_names")
		for _, field := range []string{"name", "names"} {
			names, _ := stanza.field(field)
			for i, name := range atoms(names) {
				dune.programs[syntax.ModuleName(name)] = kind
				installed[syntax.ModuleName(name)] = i < len(public) && public[i] != notInstalled
			}
		}
	}
	if len(dune.modules) == 0 {
		return nil
	}
	for module := range checked {
		if dune.programs[module] == BinaryKind && !installed[module] {
			dune.programs[module] = TestKind
		}
	}
	if joined {
		dune.libraries = nil
	}
	for target, count := range copied {
		if count > 1 {
			delete(dune.copies, target)
		}
	}
	return dune
}

func duneStanzas(args language.GenerateArgs, rep common.Reporter, file string, within []string) ([]sexp, bool) {
	if !filepath.IsLocal(file) || slices.Contains(within, file) {
		return nil, false
	}
	content, err := common.ReadOptional(filepath.Join(args.Dir, filepath.FromSlash(file)))
	if err != nil {
		common.FailRead(rep.Fail, languageName, args.Rel, file, err)
		return nil, false
	}
	if content == nil || strings.HasPrefix(string(content), ocamlSyntaxStart) {
		return nil, false
	}
	parsed, err := parseSexps(string(content))
	if err != nil {
		return nil, false
	}
	var stanzas []sexp
	for _, stanza := range parsed {
		if stanza.head() != "include" {
			stanzas = append(stanzas, stanza)
			continue
		}
		for _, included := range atoms(stanza.list[1:]) {
			more, ok := duneStanzas(args, rep, path.Join(path.Dir(file), included), append(slices.Clone(within), file))
			if !ok {
				return nil, false
			}
			stanzas = append(stanzas, more...)
		}
	}
	return stanzas, true
}

func (d *dunePackage) builds(stem string) bool {
	module := syntax.ModuleName(stem)
	return isModuleName(stem) && slices.ContainsFunc(d.modules, func(set []sexp) bool { return set == nil || holds(set, module) })
}

func (d *dunePackage) kind(stem string) string {
	return cmp.Or(d.programs[syntax.ModuleName(stem)], ModuleKind)
}

func (d *dunePackage) makes(rule sexp) {
	for _, item := range rule.list {
		if stem, source := strings.CutSuffix(item.atom, sourceExt); item.leaf && source {
			d.made[syntax.ModuleName(stem)] = item.atom
		}
		d.makes(item)
	}
}

func (d *dunePackage) unwritten(present map[string]bool) []string {
	if d == nil {
		return nil
	}
	var files []string
	for _, module := range slices.Sorted(maps.Keys(d.made)) {
		file := d.made[module]
		if d.builds(strings.TrimSuffix(file, sourceExt)) && !present[file] && d.copies[file] == "" {
			files = append(files, file)
		}
	}
	return files
}

func (d *dunePackage) library(stem string) string {
	if d == nil {
		return ""
	}
	for _, library := range d.libraries {
		if library.builds(syntax.ModuleName(stem)) {
			return library.name
		}
	}
	return ""
}

func (d *dunePackage) names(library string) bool {
	return d != nil && slices.ContainsFunc(d.libraries, func(l duneLibrary) bool { return l.name == library })
}

func (d *dunePackage) unnamedLibraries(files []string) []string {
	if d == nil {
		return nil
	}
	var names []string
	for _, library := range d.libraries {
		module := syntax.ModuleName(library.name)
		written := d.made[module] != "" || slices.ContainsFunc(files, func(file string) bool {
			stem, ext, _ := strings.Cut(file, ".")
			return strings.HasPrefix(ext, "ml") && syntax.ModuleName(stem) == module
		})
		if library.name != "" && !(written && library.builds(module)) {
			names = append(names, library.name)
		}
	}
	return names
}

func (l duneLibrary) builds(module string) bool { return l.modules == nil || holds(l.modules, module) }

func (s sexp) wrapper() string {
	if !s.enabled() {
		return ""
	}
	for _, field := range []string{"implements", "virtual_modules", "stdlib"} {
		if _, written := s.field(field); written {
			return ""
		}
	}
	if wrapped, written := s.field("wrapped"); written && !slices.Equal(atoms(wrapped), []string{"true"}) {
		return ""
	}
	if _, chosen := s.field("modules"); chosen && s.modules() == nil {
		return ""
	}
	for _, field := range []string{"name", "public_name"} {
		if names, _ := s.field(field); len(names) == 1 && isModuleName(names[0].atom) {
			return names[0].atom
		}
	}
	return ""
}

func isModuleName(stem string) bool {
	return stem != "" && !strings.ContainsFunc(stem, func(r rune) bool {
		return r != '_' && r != '\'' && (r < '0' || r > '9') && (r < 'a' || r > 'z') && (r < 'A' || r > 'Z')
	})
}

func (s sexp) modules() []sexp {
	set, written := s.field("modules")
	if !written || !readable(set) {
		return nil
	}
	return append([]sexp{}, set...)
}

func readable(set []sexp) bool {
	return !slices.ContainsFunc(set, func(item sexp) bool {
		if !item.leaf {
			return !readable(item.list)
		}
		return item.atom != everyModule && strings.ContainsAny(item.atom, ":%*{")
	})
}

func holds(set []sexp, module string) bool {
	if minus := slices.IndexFunc(set, func(item sexp) bool { return item.leaf && item.atom == `\` }); minus >= 0 {
		return holds(set[:minus], module) && !holds(set[minus+1:], module)
	}
	return slices.ContainsFunc(set, func(item sexp) bool {
		if !item.leaf {
			return holds(item.list, module)
		}
		return item.atom == everyModule || syntax.ModuleName(item.atom) == module
	})
}

func (s sexp) enabled() bool {
	for _, field := range []string{"enabled_if", "build_if"} {
		if condition, written := s.field(field); written && len(condition) == 1 {
			if possible, _ := outcomes(condition[0]); !possible {
				return false
			}
		}
	}
	return true
}

func outcomes(condition sexp) (canHold, canFail bool) {
	if condition.leaf {
		return condition.atom != "false", condition.atom != "true"
	}
	if len(condition.list) == 0 {
		return true, true
	}
	switch operands := condition.list[1:]; condition.head() {
	case "and", "or":
		either := condition.head() == "or"
		canHold, canFail = !either, either
		for _, operand := range operands {
			hold, fail := outcomes(operand)
			if either {
				canHold, canFail = canHold || hold, canFail && fail
			} else {
				canHold, canFail = canHold && hold, canFail || fail
			}
		}
		return canHold, canFail
	case "not":
		if len(operands) == 1 {
			hold, fail := outcomes(operands[0])
			return fail, hold
		}
	case "=", "<>", "<", "<=", ">", ">=":
		if same, ok := inProfile(atoms(operands)); ok && (condition.head() == "=" || condition.head() == "<>") {
			held := same == (condition.head() == "=")
			return held, !held
		}
		if order, ok := versionOrder(atoms(operands)); ok {
			held := map[string]bool{"=": order == 0, "<>": order != 0, "<": order < 0, "<=": order <= 0, ">": order > 0, ">=": order >= 0}[condition.head()]
			return held, !held
		}
	}
	return true, true
}

func inProfile(operands []string) (same, known bool) {
	at := slices.Index(operands, duneProfile)
	if len(operands) != 2 || at < 0 || strings.Contains(operands[1-at], "%{") {
		return false, false
	}
	return operands[1-at] == defaultProfile, true
}

func versionOrder(operands []string) (int, bool) {
	if len(operands) != 2 || !slices.Contains(operands, ocamlVersion) {
		return 0, false
	}
	var versions [2][]int
	for i, operand := range operands {
		versions[i] = compilerVersion()
		if operand != ocamlVersion {
			version, ok := parseVersion(operand)
			if !ok {
				return 0, false
			}
			versions[i] = version
		}
	}
	return slices.Compare(versions[0], versions[1]), true
}

func parseVersion(text string) ([]int, bool) {
	var version []int
	for part := range strings.SplitSeq(text, ".") {
		number, err := strconv.Atoi(part)
		if err != nil {
			return nil, false
		}
		version = append(version, number)
	}
	return version, true
}

func (s sexp) atomsOf(fields ...string) []string {
	for _, name := range fields {
		if items, written := s.field(name); written {
			return atoms(items)
		}
	}
	return nil
}

func (s sexp) action() sexp {
	if written, ok := s.field("action"); ok {
		return sexp{list: written}
	}
	return s
}

func (s sexp) addChecked(checked map[string]bool) {
	aliases := s.atomsOf("alias", "aliases")
	if s.head() == "alias" {
		aliases = s.atomsOf("name")
	}
	if !slices.Contains(aliases, testAlias) || !s.enabled() {
		return
	}
	for _, step := range s.action().list {
		s.addRun(step, checked)
	}
}

func (s sexp) addRun(step sexp, checked map[string]bool) {
	switch step.head() {
	case "run":
		if len(step.list) > 1 {
			if module := s.program(step.list[1].atom); module != "" {
				checked[module] = true
			}
		}
	case "progn", "concurrent", "setenv", "chdir", "no-infer":
		for _, inner := range step.list[1:] {
			s.addRun(inner, checked)
		}
	}
}

func (s sexp) program(operand string) string {
	if variable, ok := strings.CutPrefix(operand, "%{"); ok {
		variable = strings.TrimSuffix(variable, "}")
		kind, file, inline := strings.Cut(variable, ":")
		switch deps, _ := s.field("deps"); {
		case inline && (kind == "exe" || kind == "dep"):
			operand = file
		case variable == "deps":
			operand = strings.Join(atoms(deps), " ")
		default:
			operand = strings.Join(sexp{list: deps}.atomsOf(":"+variable), " ")
		}
	}
	operand = path.Clean(operand)
	for _, ext := range programExts {
		if name, ok := strings.CutSuffix(operand, ext); ok && isModuleName(name) {
			return syntax.ModuleName(name)
		}
	}
	return ""
}

func copyRule(stanza sexp) (source, target string) {
	expand := func(operand string) string {
		var values []string
		switch operand {
		case "%{deps}":
			values = stanza.atomsOf("deps")
		case "%{target}", "%{targets}":
			values = stanza.atomsOf("target", "targets")
		default:
			if dep, ok := strings.CutPrefix(operand, "%{dep:"); ok {
				operand = strings.TrimSuffix(dep, "}")
			}
			values = []string{operand}
		}
		if len(values) != 1 {
			return ""
		}
		return values[0]
	}
	action := stanza.action()
	for _, name := range []string{"copy", "copy#"} {
		if operands, ok := action.field(name); ok && len(operands) == 2 {
			source, target = expand(operands[0].atom), expand(operands[1].atom)
			if strings.HasSuffix(source, sourceExt) && strings.HasSuffix(target, sourceExt) {
				return source, target
			}
		}
	}
	return "", ""
}
