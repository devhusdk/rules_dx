package ownership

import (
	"path"
	"path/filepath"
	"regexp"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
)

const (
	shellBinaryKind = "shell_binary"
	shellTestKind   = "shell_test"
)

var (
	shellProgramKinds = []string{shellBinaryKind, shellTestKind}
	shellFamilies     = []family{shellFamily, {kind: shellBinaryKind, references: shellReferences}, {kind: shellTestKind, references: shellReferences}}
	runnableShells    = []string{"bash", "sh"}
)

func (l *leftovers) imports(rules []*rule.Rule) []any {
	imports := make([]any, len(rules))
	for i, r := range rules {
		for _, f := range shellFamilies {
			if f.kind == r.Kind() {
				imports[i] = f.imports(l.args, r, l.rep)
			}
		}
	}
	return imports
}

func (l *leftovers) shellProgram(name string) (kind string, program common.Program, ok bool) {
	if !isShell(path.Base(name)) {
		return "", program, false
	}
	if isBats(name) {
		return namedShellProgram(name)
	}
	head := l.heads.read(name, sniffBytes)
	if !head.ok || !slices.Contains(runnableShells, common.Shebang(head.data)) {
		return "", program, false
	}
	return namedShellProgram(name)
}

func namedShellProgram(name string) (kind string, program common.Program, ok bool) {
	stem := strings.TrimSuffix(name, path.Ext(name))
	target, err := common.Normalize(stem)
	if err != nil {
		return "", program, false
	}
	program = common.Program{Source: name, Binary: target, Srcs: []string{name}}
	if isBats(name) {
		if !strings.HasSuffix(stem, common.UnitTestName("")) {
			program.Binary = common.UnitTestName(target)
		}
		return shellTestKind, program, true
	}
	if stem != name && strings.HasSuffix(stem, common.UnitTestName("")) {
		return shellTestKind, program, true
	}
	program.Binary = common.BinaryName(target)
	return shellBinaryKind, program, true
}

func isBats(name string) bool { return path.Ext(name) == ".bats" }

func (l *leftovers) shellMain(r *rule.Rule) (string, bool) {
	if r == nil || !slices.Contains(shellProgramKinds, r.Kind()) {
		return "", false
	}
	mains := common.BinaryMain(l.args.File, r)
	if len(mains) != 1 {
		return "", false
	}
	kind, program, ok := namedShellProgram(mains[0])
	return mains[0], ok && kind == r.Kind() && program.Binary == r.Name()
}

func (l *leftovers) isGeneratedProgram(r *rule.Rule) bool {
	main, generated := l.shellMain(r)
	if !generated {
		return false
	}
	_, _, runs := l.shellProgram(main)
	return runs
}

func (l *leftovers) isStaleProgram(entries *common.Entries, r *rule.Rule) bool {
	if !slices.Contains(shellProgramKinds, r.Kind()) {
		return false
	}
	main, generated := l.shellMain(r)
	return l.moved[r.Name()] || l.lost(r) || generated && l.anyFolder(main, l.packaged) && entries.Unedited(r)
}

func (l *leftovers) splitShell(entries *common.Entries, claimants []common.Claimant, files []string) (rules []*rule.Rule, claims []common.Claimant, library []string) {
	programs := make(map[string][]common.Program)
	for _, name := range slices.Sorted(slices.Values(files)) {
		kind, program, runs := l.shellProgram(name)
		if !runs || l.staysInLibrary(entries, kind, program) {
			library = append(library, name)
			continue
		}
		programs[kind] = append(programs[kind], program)
	}
	args := l.args
	args.RegularFiles = l.files()
	var planned []common.PlannedRule
	for _, kind := range shellProgramKinds {
		planned = append(planned, common.ProgramSpec{
			Kind:          kind,
			CoveringKinds: shellProgramKinds,
			MayBeProgram:  func(src string) bool { return isShell(path.Base(src)) },
		}.Plan(args, l.kinds, programs[kind])...)
	}
	claims, left := common.ProgramClaims(planned)
	for i := range claims {
		claims[i].Sole = false
	}
	claims = common.YieldClaims(l.args, languageName, claims)
	kept := left()
	for _, p := range planned {
		if !slices.ContainsFunc(kept, func(k common.PlannedRule) bool { return k.Source == p.Source }) {
			library = append(library, p.Reads...)
		}
	}
	for _, p := range kept {
		if p.Rule.Kind() == shellBinaryKind {
			l.targets[strings.TrimPrefix(p.Source, args.Rel+"/")] = ":" + p.Rule.Name()
		}
	}
	for _, p := range kept {
		source := strings.TrimPrefix(p.Source, args.Rel+"/")
		if content, ok := common.ReadReported(l.rep.Fail, languageName, args.Dir, args.Rel, source); ok {
			l.setData(p.Rule, []common.SourceFile{{Name: source, Content: content}})
		}
		rules = append(rules, p.Rule)
	}
	return rules, append(claimants, claims...), library
}

func ownsMissing(_ string, kind common.EntryKind) bool { return kind == common.MissingEntry }

func programTargets(args language.GenerateArgs, kinds map[string]rule.KindInfo) map[string]string {
	targets := make(map[string]string)
	if args.File == nil {
		return targets
	}
	for _, r := range args.File.Rules {
		if r.Kind() != shellBinaryKind {
			continue
		}
		if mains := common.BinaryMain(args.File, r); len(mains) == 1 && isShell(path.Base(mains[0])) {
			targets[mains[0]] = ":" + r.Name()
		}
	}
	return targets
}

func (l *leftovers) setData(r *rule.Rule, sources []common.SourceFile) {
	if !slices.Contains(shellProgramKinds, r.Kind()) {
		return
	}
	args := l.args
	args.RegularFiles = l.walked()
	var data []string
	for _, source := range sources {
		sourced := shellReferences(args.Config, path.Join(args.Rel, source.Name), source.Content)
		for _, name := range scriptFolderReferences(source.Content) {
			file := path.Join(path.Dir(source.Name), name)
			if file == source.Name || !slices.Contains(args.RegularFiles, file) || slices.Contains(sourced, path.Join(args.Rel, file)) {
				continue
			}
			if target, ok := l.targets[file]; ok {
				file = target
			}
			data = append(data, file)
		}
	}
	slices.Sort(data)
	common.NewEntries(args, l.kinds).Set(r, "data", slices.Compact(data), ownsMissing)
}

const (
	scriptPath   = `(?:\$0|\$\{0\}|\$BASH_SOURCE|\$\{BASH_SOURCE(?:\[0\])?\})`
	scriptDir    = `\$\(dirname (?:-- )?"?` + scriptPath + `"?\)`
	scriptFolder = `(?:` + scriptDir + `|\$\(cd (?:-- )?"?` + scriptDir + `"?(?: *>/dev/null)?(?: 2>&1)? && pwd(?: -P)?\)|\$\{(?:0|BASH_SOURCE(?:\[0\])?)%/\*\})`
)

var folderVariable = regexp.MustCompile(`(?m)(?:^|[; \t])([A-Za-z_][A-Za-z0-9_]*)="?` + scriptFolder + `"?(?:$|[; \t])`)

func scriptFolderReferences(content []byte) []string {
	folders := []string{scriptFolder}
	for _, match := range folderVariable.FindAllSubmatch(content, -1) {
		name := string(match[1])
		folders = append(folders, `\$`+name+`\b`, `\$\{`+name+`\}`)
	}
	reference := regexp.MustCompile(`(?:` + strings.Join(folders, "|") + `)"?/([A-Za-z0-9_./+-]+)`)
	var names []string
	for _, match := range reference.FindAllSubmatchIndex(content, -1) {
		if rest := content[match[1]:]; len(rest) > 0 && strings.IndexByte("$`{*?[\\", rest[0]) >= 0 {
			continue
		}
		if name := path.Clean(string(content[match[2]:match[3]])); path.Base(name) != ".." && name != "." {
			names = append(names, name)
		}
	}
	return names
}

func (l *leftovers) staysInLibrary(entries *common.Entries, kind string, program common.Program) bool {
	file := path.Join(l.args.Rel, program.Source)
	if !l.sourcedScripts()[file] && !common.IsFixtureFile(l.args.Config, file) {
		return false
	}
	existing := common.ExistingRule(l.args.File, kind, program.Binary)
	if !l.isGeneratedProgram(existing) || !slices.Equal(common.BinaryMain(l.args.File, existing), program.Srcs) {
		return true
	}
	// Why: a test that ran before must still run, and a name that others use must still exist.
	if kind == shellTestKind || !entries.Unedited(existing) || common.Named(l.args, existing.Name()) {
		return false
	}
	l.moved[existing.Name()] = true
	return true
}

func (l *leftovers) sourcedScripts() map[string]bool {
	c := l.args.Config
	return common.Cached(c, "sourced scripts", "", func() map[string]bool {
		sourced := make(map[string]bool)
		l.walkRepository(isShell, func(rel string) {
			file := filepath.Join(c.RepoRoot, filepath.FromSlash(rel))
			if !isLeftover("shell")(path.Base(rel)) {
				if head, err := common.ReadHead(file, sniffBytes); err != nil || !startsShell(head) {
					return
				}
			}
			content, err := common.ReadSource(file)
			if err != nil {
				common.NoteSkipped(languageName, rel, err)
				return
			}
			for _, name := range shellReferences(c, rel, content) {
				if name != rel {
					sourced[name] = true
				}
			}
		})
		return sourced
	})
}

var (
	sourceCommand   = regexp.MustCompile(`(?m)(?:^|[;&|({!]|\b(?:then|do|else|if|elif|while|until|command|builtin)[ \t])[ \t]*(?:source|\.)[ \t]+`)
	loadCommand     = regexp.MustCompile(`(?m)^[ \t]*load[ \t]+`)
	sourceDirective = regexp.MustCompile(`(?m)^[ \t]*#[ \t]*shellcheck[ \t](?:[^\n]*[ \t])?source=([^ \t\r\n]+)`)
)

const expansion = "\x00"

func shellReferences(c *config.Config, file string, content []byte) []string {
	var words []string
	for _, match := range sourceDirective.FindAllSubmatch(content, -1) {
		words = append(words, strings.Replace(strings.Trim(string(match[1]), `"'`), "SCRIPTDIR", expansion, 1))
	}
	text := string(content)
	if isBats(file) {
		for _, match := range loadCommand.FindAllStringIndex(text, -1) {
			word := shellWord(text[match[1]:])
			words = append(words, word, word+".bash")
		}
	}
	for _, match := range sourceCommand.FindAllStringIndex(text, -1) {
		words = append(words, shellWord(text[match[1]:]))
	}
	var found []string
	for _, word := range words {
		if script := sourcedFile(c, file, word); script != "" {
			found = append(found, script)
		}
	}
	return found
}

func sourcedFile(c *config.Config, file, word string) string {
	name := strings.TrimPrefix(word, expansion+"/")
	if name == "" || strings.Contains(name, expansion) || path.IsAbs(name) || strings.HasPrefix(name, "~") {
		return ""
	}
	// Why: the folder comes from a variable or the current folder, which can be that of the script or one above it.
	for dir := range common.Parents(file) {
		if script := path.Join(dir, name); inRepository(script) && common.IsFile(c, script) {
			return script
		}
	}
	return ""
}

func shellWord(text string) string {
	var word strings.Builder
	quoted := false
	for i := 0; i < len(text); i++ {
		switch char := text[i]; {
		case char == '\\' && i+1 < len(text):
			i++
			word.WriteByte(text[i])
		case char == '"':
			quoted = !quoted
		case char == '\'' && !quoted:
			end := strings.IndexByte(text[i+1:], '\'')
			if end < 0 {
				return word.String()
			}
			word.WriteString(text[i+1 : i+1+end])
			i += end + 1
		case char == '$' || char == '`':
			word.WriteString(expansion)
			i += expansionLength(text[i:]) - 1
		case char == '\n' || !quoted && strings.IndexByte(" \t\r;&|()<>", char) >= 0:
			return word.String()
		default:
			word.WriteByte(char)
		}
	}
	return word.String()
}

var shellVariable = regexp.MustCompile(`^\$(?:[A-Za-z_][A-Za-z0-9_]*|.)`)

func expansionLength(text string) int {
	if text[0] == '`' {
		if end := strings.IndexByte(text[1:], '`'); end >= 0 {
			return end + 2
		}
		return len(text)
	}
	if len(text) < 2 || text[1] != '(' && text[1] != '{' {
		return max(1, len(shellVariable.FindString(text)))
	}
	depth := 0
	for i := 1; i < len(text); i++ {
		switch text[i] {
		case '(', '{':
			depth++
		case ')', '}':
			if depth--; depth == 0 {
				return i + 1
			}
		}
	}
	return len(text)
}
