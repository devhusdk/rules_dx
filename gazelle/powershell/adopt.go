package powershell

import (
	"path"
	"path/filepath"
	"regexp"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/devhusdk/rules_dx/gazelle/common"
)

var (
	scriptWord      = regexp.MustCompile(`(?i)[\w.\-]+\.ps1\b`)
	definedCommand  = regexp.MustCompile(`(?im)\b(?:function|filter|workflow|configuration|class|enum)\s+(?:(?:global|script|local|private):)?([\w\-]+)|\b(?:set-alias|new-alias|sal|nal)\s+(?:-name\s+)?['"]?([\w\-]+)`)
	exportedNames   = regexp.MustCompile(`(?is)\b(?:functions|cmdlets|aliases)toexport\s*=\s*(@\([^)]*\)|[^\r\n]*)`)
	exportedName    = regexp.MustCompile(`[\w\-]+`)
	computedCommand = regexp.MustCompile(`(?i)\b(?:function|alias):`)
)

type adopter struct {
	args   language.GenerateArgs
	owners *common.Owners
	fail   common.FailFunc
	rep    common.Reporter
	joins  map[string][]string
}

func newAdopter(args language.GenerateArgs, owners *common.Owners, rep common.Reporter) *adopter {
	return &adopter{args: args, owners: owners, fail: rep.Fail, rep: rep, joins: make(map[string][]string)}
}

func (a *adopter) place(modules []string, conventional string, unkept *common.Owners) []string {
	var holders, left []string
	named := make(map[string][]string)
	for _, src := range modules {
		names, _ := unkept.Names(src, LibraryKind)
		holders = append(holders, names...)
		named[ModuleName(src)] = append(named[ModuleName(src)], names...)
	}
	slices.Sort(holders)
	holders = slices.Compact(holders)
	only := ""
	if len(holders) == 1 && holders[0] != conventional {
		only = holders[0]
	}
	for _, src := range unkept.Left(modules, LibraryKind, conventional) {
		into := named[ModuleName(src)]
		if only != "" {
			into = holders
		}
		if len(into) == 0 || slices.Contains(into, conventional) {
			left = append(left, src)
			continue
		}
		for _, name := range slices.Compact(slices.Sorted(slices.Values(into))) {
			a.joins[name] = append(a.joins[name], src)
		}
	}
	return left
}

func (a *adopter) adoption() common.Adoption {
	return common.Adoption{Kinds: pwshKinds, Read: a.read}
}

func (a *adopter) read(r *rule.Rule, files []common.SourceFile) common.SourceImports {
	listed := make(map[string]bool)
	for _, file := range files {
		listed[file.Name] = true
	}
	var joined []string
	join := func(name string) {
		content, err := common.ReadText(filepath.Join(a.args.Dir, filepath.FromSlash(name)))
		if err != nil {
			common.FailRead(a.fail, languageName, a.args.Rel, name, err)
			return
		}
		listed[name] = true
		joined = append(joined, name)
		files = append(files, common.SourceFile{Name: name, Content: content})
	}
	if r.Kind() == LibraryKind {
		for _, name := range a.joins[r.Name()] {
			join(name)
		}
		for i := 0; i < len(files); i++ {
			script := parseFile(files[i])
			if isModuleFile(files[i].Name) {
				loaded, _ := loadedScripts(a.args, files[i].Name, script, a.rep)
				for _, name := range loaded {
					if !listed[name] && a.free(name) {
						join(name)
					}
				}
			}
			for _, sibling := range script.Siblings {
				name := path.Join(path.Dir(files[i].Name), sibling)
				switch {
				case listed[name]:
				case a.free(name):
					join(name)
				default:
					a.noticeHeld(r, files[i].Name, name)
				}
			}
		}
	}
	if len(joined) > 0 {
		common.JoinSources(a.args, pwshKinds, r, joined)
	}
	scripts := make(map[string]bool)
	for name := range listed {
		scripts[strings.ToLower(path.Base(name))] = true
	}
	out := common.ReadNames(files, func(file common.SourceFile) common.SourceNames {
		script := parseFile(file)
		names := common.SourceNames{Imports: script.Imports, Partial: script.Computed ||
			slices.ContainsFunc(scriptWord.FindAllString(string(file.Content), -1), func(word string) bool { return !scripts[strings.ToLower(word)] })}
		if isModuleFile(file.Name) {
			names.Declares = []string{ModuleName(file.Name)}
		}
		return names
	})
	out.Partial = out.Partial || len(joined) > 0
	return out
}

func (a *adopter) noticeHeld(r *rule.Rule, from, name string) {
	holders, _ := a.owners.Names(name, LibraryKind)
	if len(holders) == 0 || !common.IsFile(a.args.Config, path.Join(a.args.Rel, name)) {
		return
	}
	if written := common.ExistingRule(a.args.File, r.Kind(), r.Name()); written != nil {
		own := label.New("", a.args.Rel, r.Name())
		for _, dep := range common.ExprSources(a.args.File, written.Attr("deps")) {
			if to := common.CanonicalLabel(own, dep); to.Repo == "" && to.Pkg == a.args.Rel && slices.Contains(holders, to.Name) {
				return
			}
		}
	}
	common.NoticeMissingDep(a.args.File, r, ":"+holders[0], from+" runs "+name+", which that library lists")
}

func (a *adopter) free(name string) bool {
	holders, unnamed := a.owners.Names(name, LibraryKind)
	return len(holders) == 0 && !unnamed && !IsTestSource(name) && common.IsFile(a.args.Config, path.Join(a.args.Rel, name))
}

func parseFile(file common.SourceFile) Script {
	return ParseScript(file.Content, strings.HasSuffix(file.Name, ManifestExt))
}

func commands(content []byte) (names []string, computed bool) {
	for _, match := range definedCommand.FindAllSubmatch(content, -1) {
		names = append(names, string(match[1])+string(match[2]))
	}
	for _, match := range exportedNames.FindAllSubmatch(content, -1) {
		names = append(names, exportedName.FindAllString(string(match[1]), -1)...)
	}
	return names, computedCommand.Match(content)
}

func (l *pwshLang) loadedCommands(c *config.Config, r *rule.Rule, f *rule.File) (names []string, known bool) {
	for _, src := range common.LocalSources(f, r, "srcs") {
		if !common.IsFile(c, path.Join(f.Pkg, src)) {
			return nil, false
		}
		content, err := common.ReadText(filepath.Join(c.RepoRoot, filepath.FromSlash(f.Pkg), filepath.FromSlash(src)))
		if err != nil {
			l.FailRead(f.Pkg, src, err)
			return nil, false
		}
		defined, computed := commands(content)
		if computed {
			return nil, false
		}
		names = append(names, defined...)
	}
	return names, true
}
