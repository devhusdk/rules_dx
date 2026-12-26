package julia

import (
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/devhusdk/rules_dx/gazelle/common"
)

const entryAttr = "entry"

func defaultEntry(name string, srcs []string) string {
	for _, entry := range []string{name + sourceExt, SrcDir + "/" + name + sourceExt} {
		if slices.Contains(srcs, entry) {
			return entry
		}
	}
	return ""
}

func packageName(r *rule.Rule) string {
	if entry := r.AttrString(entryAttr); entry != "" {
		return strings.TrimSuffix(path.Base(strings.ReplaceAll(entry, ":", "/")), sourceExt)
	}
	return r.Name()
}

type adopter struct {
	args     language.GenerateArgs
	kinds    map[string]rule.KindInfo
	owners   *common.Owners
	rep      common.Reporter
	parsed   map[string]source
	joins    map[string][]string
	entries  map[string]string
	joinable map[string]bool
}

func newAdopter(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep common.Reporter) *adopter {
	a := &adopter{
		args: args, kinds: kinds, owners: common.FileOwners(args, kinds), rep: rep,
		parsed: make(map[string]source), joins: make(map[string][]string), entries: make(map[string]string), joinable: make(map[string]bool),
	}
	if args.File == nil {
		return a
	}
	for _, r := range args.File.Rules {
		if _, ours := juliaKinds[r.Kind()]; !ours || r.ShouldKeep() {
			continue
		}
		own := append(a.held(r), a.mainOf(r)...)
		included, _ := a.included(own)
		for _, file := range included {
			if !slices.Contains(own, file) && a.unlisted(file) {
				a.join(r.Name(), file)
			}
		}
	}
	return a
}

func (a *adopter) held(r *rule.Rule) []string {
	held := a.owners.Where(func(o common.Owner) bool { return o.Ours() && o.Kind == r.Kind() && o.Name == r.Name() })
	var files []string
	for file := range held {
		if common.IsFile(a.args.Config, path.Join(a.args.Rel, file)) {
			files = append(files, file)
		}
	}
	slices.Sort(files)
	return files
}

func (a *adopter) mainOf(r *rule.Rule) []string {
	main := r.Name() + sourceExt
	if r.Kind() == LibraryKind || r.Attr("main") != nil || !common.IsFile(a.args.Config, path.Join(a.args.Rel, main)) {
		return nil
	}
	return []string{main}
}

func (a *adopter) join(name, file string) {
	if !slices.Contains(a.joins[name], file) {
		a.joins[name] = append(a.joins[name], file)
	}
}

func (a *adopter) joined(file string) bool {
	for _, files := range a.joins {
		if slices.Contains(files, file) {
			return true
		}
	}
	return false
}

func (a *adopter) unlisted(file string) bool {
	free, known := a.joinable[file]
	if !known {
		nested := slices.ContainsFunc(slices.Collect(common.Parents(file)), func(dir string) bool {
			return dir != "" && dir != "." && common.HasBuildFile(a.args.Config, path.Join(a.args.Rel, dir))
		})
		free = !nested && !slices.ContainsFunc(a.owners.Of(file), common.Owner.Ours) && len(common.Placeable(a.args, a.kinds, []string{file})) > 0
		a.joinable[file] = free
	}
	return free
}

func (a *adopter) parse(file string) source {
	if parsed, ok := a.parsed[file]; ok {
		return parsed
	}
	content, err := common.ReadSource(filepath.Join(a.args.Dir, filepath.FromSlash(file)))
	if err != nil {
		common.FailRead(a.rep.Fail, languageName, a.args.Rel, file, err)
	}
	a.parsed[file] = parseSource(content)
	return a.parsed[file]
}

func (a *adopter) included(files []string) (reached []string, computed bool) {
	reached = slices.Clone(files)
	for i := 0; i < len(reached); i++ {
		parsed := a.parse(reached[i])
		computed = computed || parsed.computed
		for _, include := range parsed.includes {
			file := path.Join(path.Dir(reached[i]), include.file)
			switch {
			case !include.literal:
				computed = true
			case !common.IsLocalPath(file) || !common.IsFile(a.args.Config, path.Join(a.args.Rel, file)):
			case !slices.Contains(reached, file):
				reached = append(reached, file)
			}
		}
	}
	return reached, computed
}

func (a *adopter) sources(kind, name, entry string, files []string) []string {
	if holders, _ := a.owners.Names(entry, kind); len(holders) > 0 && !slices.Contains(holders, name) {
		for _, file := range a.owners.Left(files, kind, holders[0]) {
			if a.unlisted(file) && !a.joined(file) {
				a.join(holders[0], file)
			}
		}
		if kind == LibraryKind {
			a.entries[holders[0]] = entry
		}
		return nil
	}
	left := a.owners.Left(files, kind, name)
	if !slices.Contains(left, entry) {
		return nil
	}
	needed, computed := a.included([]string{entry})
	return slices.DeleteFunc(slices.Clone(files), func(file string) bool {
		if computed || slices.Contains(needed, file) {
			return false
		}
		return !slices.Contains(left, file) || a.joined(file) && !slices.Contains(a.joins[name], file)
	})
}

func (a *adopter) owns(names ...string) func(*rule.Rule) bool {
	return func(r *rule.Rule) bool {
		return Owns(r) && (slices.Contains(names, r.Name()) || !common.HasSourceOnDisk(a.args, r))
	}
}

func (a *adopter) adoption() common.Adoption {
	return common.Adoption{
		Kinds:  juliaKinds,
		Judged: []string{entryAttr},
		Also:   a.mainOf,
		Read: func(r *rule.Rule, files []common.SourceFile) common.SourceImports {
			var names []string
			for _, file := range files {
				names = append(names, file.Name)
			}
			if entry := a.entries[r.Name()]; entry != "" && r.Kind() == LibraryKind && r.Attr(entryAttr) == nil && defaultEntry(r.Name(), names) == "" {
				r.SetAttr(entryAttr, entry)
			}
			if joined := a.joins[r.Name()]; len(joined) > 0 {
				a.addSources(r, joined)
				for _, name := range joined {
					names = append(names, name)
					files = append(files, common.SourceFile{Name: name})
				}
			}
			reached, computed := a.included(names)
			out := common.ReadNames(files, func(file common.SourceFile) common.SourceNames {
				parsed := a.parse(file.Name)
				if r.Kind() == LibraryKind && strings.HasPrefix(file.Name, ExtDir+"/") {
					return common.SourceNames{Declares: []string{packageName(r)}, Mentioned: parsed.imports}
				}
				found := common.SourceNames{Imports: parsed.imports}
				if r.Kind() == LibraryKind {
					found.Declares = []string{packageName(r)}
				}
				return found
			})
			out.Partial = computed || len(reached) > len(names)
			return out
		},
	}
}

func (a *adopter) addSources(r *rule.Rule, joined []string) {
	from := label.New(a.args.Config.RepoName, a.args.Rel, r.Name())
	entries := common.NewEntries(a.args, a.kinds)
	gone := make(map[label.Label]bool)
	for _, src := range common.LocalSources(a.args.File, common.ExistingRule(a.args.File, r.Kind(), r.Name()), "srcs") {
		if entries.Gone(src) {
			gone[common.CanonicalLabel(from, src)] = true
		}
	}
	r.SetAttr("srcs", common.KeepListedExcept(from, a.args.File, "srcs", rule.ExprFromValue(joined), gone))
}
