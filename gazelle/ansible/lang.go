package ansible

import (
	"path"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/repo"
	"github.com/bazelbuild/bazel-gazelle/resolve"
)

const (
	languageName = "ansible"
	ecosystem    = "ansible"
	hintsKey     = "dx_ansible_hints"
)

type ansibleLang struct {
	*common.SingleLang
}

func NewLanguage() language.Language {
	l := &ansibleLang{}
	l.SingleLang = common.NewSingleLang(common.SingleLangSpec{
		LanguageName:        languageName,
		LibraryKind:         LibraryKind,
		Kinds:               map[string]rule.KindInfo{LibraryKind: common.LibraryKindInfo("playbooks")},
		DefsPackage:         "ansible:defs.bzl",
		ImportAttr:          "srcs",
		IsImportSource:      isYAML,
		Places:              func(string) bool { return false },
		IsStdLib:            isBuiltinCollection,
		Lookups:             lookups,
		External:            ecosystem,
		MissingExternalHint: missingCollection,
		UnresolvedHint:      "or add an exact # gazelle:resolve ansible mapping",
		Generate:            generateRules,
		Resolve:             l.Resolve,
	})
	return l
}

func missingCollection(c *config.Config, _, name string) string {
	if elsewhere := common.ExternalElsewhere(c, ecosystem, name); elsewhere != "" {
		return elsewhere
	}
	return "add " + name + " to " + common.ManifestName(ecosystem) + " and run dx generate --apply"
}

func lookups(pkg, name string) []string {
	role, ok := strings.CutPrefix(name, rolesPrefix)
	if !ok {
		return []string{name}
	}
	var keys []string
	for dir := range common.Ancestors(pkg) {
		keys = append(keys, pathPrefix+path.Join(dir, "roles", role), pathPrefix+path.Join(dir, role))
	}
	return append(keys, name)
}

func (l *ansibleLang) Imports(c *config.Config, r *rule.Rule, f *rule.File) []resolve.ImportSpec {
	if r.Kind() != LibraryKind || f == nil {
		return nil
	}
	var specs []resolve.ImportSpec
	add := func(name string) {
		if spec := (resolve.ImportSpec{Lang: languageName, Imp: name}); !slices.Contains(specs, spec) {
			specs = append(specs, spec)
		}
	}
	for _, src := range common.LocalSources(f, r, "srcs") {
		file := path.Join(f.Pkg, src)
		add(pathPrefix + file)
		dir := strings.TrimPrefix(path.Dir(file), ".")
		local := collectionAt(c, dir)
		if local.name != "" && file == path.Join(local.dir, galaxyFile) {
			add(local.name)
		}
		role, _, ok := roleOf(c, file)
		if !ok || file != primaryMain(c, role) {
			continue
		}
		add(pathPrefix + role)
		if role == "" {
			continue
		}
		add(rolesPrefix + path.Base(role))
		if name, inCollection := strings.CutPrefix(role, path.Join(local.dir, "roles")+"/"); inCollection && local.name != "" {
			add(rolesPrefix + local.name + "." + strings.ReplaceAll(name, "/", "."))
		}
	}
	return l.Indexed(r, f, specs)
}

func (l *ansibleLang) Resolve(c *config.Config, ix *resolve.RuleIndex, _ *repo.RemoteCache, r *rule.Rule, raw any, from label.Label) {
	defer common.KeepDeps(c, from, r)
	spec := l.ResolveSpecFor(c, r, from)
	hints := common.As[map[string]string](r.PrivateAttr(hintsKey))
	fail := spec.FailUnresolved
	spec.FailUnresolved = func(from label.Label, name, module, hint string) {
		if own := hints[name]; own != "" {
			hint = own
		}
		fail(from, name, module, hint)
	}
	common.ResolveSingle(c, ix, r, raw, from, spec)
}

func generateRules(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep common.Reporter) language.GenerateResult {
	s := newScanner(args, kinds, rep)
	s.discover()
	if !s.failed {
		s.followListed()
	}
	entries := common.NewEntries(args, kinds)
	r := s.library(entries)
	if s.failed {
		return language.GenerateResult{}
	}
	rep.Adopt(adoption(args, kinds, rep, s.srcs))
	var result language.GenerateResult
	if r != nil {
		if srcs := s.sources(); len(srcs) > 0 {
			claim := common.Claimant{Name: targetName, Source: path.Join(args.Rel, srcs[0]), Kind: LibraryKind}
			if err := common.CheckClaims(args.File, args.OtherGen, []common.Claimant{claim}); err != nil {
				s.fail("%v", err)
				return language.GenerateResult{}
			}
		}
		common.MarkFixtureTestonly(args, r)
		r.SetPrivateAttr(hintsKey, s.hints)
		result = language.GenerateResult{Gen: []*rule.Rule{r}, Imports: []any{common.WrapRefImportSet(s.imports())}}
	}
	return common.MergeStaleOwned(args, result, kinds, func(existing *rule.Rule) bool {
		return existing.Name() == targetName || common.AllMatch(existing.AttrStrings("srcs"), entries.Gone)
	})
}

func (s *scanner) library(entries *common.Entries) *rule.Rule {
	for {
		found := len(s.srcs)
		r := rule.NewRule(LibraryKind, targetName)
		entries.SetInherited(r, "srcs", nil, s.sources(), func(entry string, kind common.EntryKind) bool {
			return kind == common.MissingEntry || kind == common.FileEntry && isYAML(entry)
		})
		if r.Attr("srcs") == nil {
			return nil
		}
		for _, src := range common.LocalSources(s.args.File, r, "srcs") {
			s.start(path.Join(s.args.Rel, src))
		}
		if s.failed || len(s.srcs) == found {
			entries.SetInherited(r, "playbooks", nil, s.playbookSources(), func(entry string, kind common.EntryKind) bool {
				return kind == common.MissingEntry
			})
			return r
		}
	}
}

func init() { common.RegisterLanguage(NewLanguage) }
