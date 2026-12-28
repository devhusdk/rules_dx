package rust

import (
	"cmp"
	"errors"
	"fmt"
	"maps"
	"os"
	"path"
	"path/filepath"
	"regexp"
	"slices"
	"strings"
	"sync"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/repo"
	"github.com/bazelbuild/bazel-gazelle/resolve"
	bzl "github.com/bazelbuild/buildtools/build"

	"github.com/devhusdk/rules_dx/gazelle/common"
)

const unresolvedHint = "add a local crate, Cargo mapping, or exact # gazelle:resolve"

var compileDepAttrs = []string{"crate", "proc_macro_deps"}

type writtenImports struct {
	refs       []common.ImportRef
	listed     []string
	crates     map[string]string
	hints      map[string]string
	declared   map[string]bool
	noManifest bool
}

type writtenManifest struct {
	manifest *cargoManifest
	hub      packageHub
	locked   lockedCrates
}

func (l *rustLang) adopter() *common.SingleLang {
	if l.written == nil {
		l.written = common.NewSingleLang(common.SingleLangSpec{
			LanguageName:   languageName,
			LibraryKind:    libraryKind,
			ExtraKinds:     slices.Sorted(maps.Keys(rustKinds)),
			Kinds:          rustKinds,
			CompileDeps:    compileDepAttrs,
			UnresolvedHint: unresolvedHint,
			Resolve:        l.resolveWritten,
		})
	}
	return l.written
}

func (l *rustLang) adoptWritten(args language.GenerateArgs, result language.GenerateResult) language.GenerateResult {
	manifest := sync.OnceValues(func() (writtenManifest, error) { return l.manifestFor(args) })
	return l.adopter().AdoptInto(args, result, common.Adoption{
		Kinds: rustKinds,
		Read: func(r *rule.Rule, files []common.SourceFile) common.SourceImports {
			return l.readWritten(args, manifest, r, files)
		},
	})
}

func (l *rustLang) manifestFor(args language.GenerateArgs) (writtenManifest, error) {
	if !hasCargoManifest(args) {
		return writtenManifest{}, nil
	}
	manifest, err := l.readManifest(args)
	if err != nil || manifest.virtual {
		return writtenManifest{}, err
	}
	if renameErr := l.resolveProviderCrates(args, manifest); renameErr != nil {
		return writtenManifest{}, renameErr
	}
	locked, err := l.lockedCratesOf(args.Config.RepoRoot, args.Rel, manifest)
	if err != nil {
		return writtenManifest{}, err
	}
	return writtenManifest{manifest: manifest, hub: l.hubForPackage(args.Config, args.File, args.Rel, manifest), locked: locked}, nil
}

func (l *rustLang) readManifest(args language.GenerateArgs) (*cargoManifest, error) {
	manifestPath := path.Join(args.Rel, cargoManifestFile)
	content, err := os.ReadFile(filepath.Join(args.Dir, cargoManifestFile))
	if err != nil {
		return nil, fmt.Errorf("rust: %s: %w", manifestPath, err)
	}
	manifest, err := parseCargoManifest(manifestPath, content)
	if err != nil || manifest.virtual {
		return manifest, err
	}
	if inheritErr := l.inheritWorkspace(args, manifestPath, manifest); inheritErr != nil {
		return manifest, inheritErr
	}
	return manifest, l.unifyFeatures(args.Config.RepoRoot, args.Rel, manifest)
}

func (l *rustLang) readWritten(args language.GenerateArgs, manifestOf func() (writtenManifest, error), r *rule.Rule, files []common.SourceFile) common.SourceImports {
	unread := common.SourceImports{Imports: writtenImports{}, Partial: true}
	subject, linked := r, ""
	if r.Attr("crate") != nil {
		name, sibling := common.SiblingName(args.Config, args.Rel, r.AttrString("crate"))
		i := slices.IndexFunc(args.File.Rules, func(other *rule.Rule) bool { return other.Name() == name })
		if !sibling || i < 0 || r.Attr("srcs") != nil {
			return unread
		}
		subject, linked = args.File.Rules[i], name
	}
	tree, root, err := writtenTree(args.Rel, subject, files, r.Kind() == testKind)
	if err != nil {
		common.NoticeUnchecked(args.File, r, strings.TrimPrefix(err.Error(), languageName+": "))
		return unread
	}
	found, err := manifestOf()
	if err != nil {
		l.fail(common.InPackage(args.Rel), "%v", err)
		return unread
	}
	edition := cmp.Or(subject.AttrString("edition"), rulesDxEdition)
	if subject.Attr("edition") == nil && found.manifest != nil {
		edition = found.manifest.edition
	}
	imports := importsForEdition(tree, edition, root)
	hand := splitDeps(args.File, r.Attr("deps"))
	written := writtenImports{listed: hand.labels(args.File), declared: imports.declared, noManifest: found.manifest == nil}
	macros, _ := common.ReadItems(args.File, r.Attr("proc_macro_deps"))
	for _, item := range macros {
		written.listed = append(written.listed, item.Value)
	}
	covered, renames, aliased := hand.covers(), map[string]bool{}, false
	for _, holder := range []*rule.Rule{r, subject} {
		if aliases := holder.Attr("aliases"); aliases != nil {
			aliased = true
			for name := range aliasedDeps(aliases) {
				renames[name] = true
			}
		}
	}
	if subject != r {
		tested := splitDeps(args.File, subject.Attr("deps"))
		written.listed = append(written.listed, tested.labels(args.File)...)
		covered = covered || tested.covers()
	}
	uses, paths := imports.production, imports.pathRefs
	if r.Kind() == testKind {
		uses, paths = slices.Concat(uses, imports.test), slices.Concat(paths, imports.pathRefsTest)
	}
	if subject != r {
		compiled := setOf(slices.Concat(imports.production, imports.pathRefs))
		inLibrary := func(name string) bool { return compiled[name] }
		uses = slices.DeleteFunc(slices.Clone(imports.test), inLibrary)
		paths = slices.DeleteFunc(slices.Clone(imports.pathRefsTest), inLibrary)
	}
	external := found.place(&written, r.Kind(), aliased)
	add := func(names []string, optional bool) {
		for _, name := range names {
			if !renames[name] && !(external[name] && covered) {
				written.refs = append(written.refs, common.ImportRef{Spec: name, Root: name, Optional: optional || covered || aliased})
			}
		}
	}
	add(uses, false)
	add(paths, true)
	return common.SourceImports{
		Imports: written,
		Linked:  linked,
		Partial: aliased || includesUnlisted(files) || r.Attr("proc_macro_deps") != nil || subject.Attr("proc_macro_deps") != nil,
	}
}

var macroExport = regexp.MustCompile(`#\s*!?\s*\[[^\]]*\bmacro_export\b`)

type macroSource struct {
	text   string
	unread bool
}

type macroLibrary struct {
	crate *regexp.Regexp
	read  func() macroSource
}

func (l *rustLang) recordMacros(c *config.Config, r *rule.Rule, file *rule.File) {
	if file == nil {
		return
	}
	if l.macroLibraries == nil {
		l.macroLibraries = make(map[label.Label]macroLibrary)
	}
	names, complete := common.ReadableSources(file, r, "srcs")
	l.macroLibraries[label.New("", file.Pkg, r.Name())] = macroLibrary{
		crate: regexp.MustCompile(`\b` + regexp.QuoteMeta(effectiveCrateName(r)) + `\b`),
		read: sync.OnceValue(func() macroSource {
			var files []common.SourceFile
			var text strings.Builder
			for _, name := range names {
				content, err := common.ReadSource(filepath.Join(c.RepoRoot, filepath.FromSlash(path.Join(file.Pkg, name))))
				if err != nil {
					complete = false
					continue
				}
				files = append(files, common.SourceFile{Name: name, Content: content})
				text.Write(content)
				text.WriteByte('\n')
			}
			source := macroSource{unread: !complete || includesUnlisted(files)}
			if macroExport.MatchString(text.String()) {
				source.text = text.String()
			}
			return source
		}),
	}
}

func (l *rustLang) macroUses(library label.Label, deps []label.Label) common.MacroUse {
	exporter, ok := l.macroLibraries[library]
	if !ok {
		return common.MacroUse{}
	}
	source := exporter.read()
	return common.MacroUse{Unread: source.unread, Named: slices.ContainsFunc(deps, func(dep label.Label) bool {
		used, local := l.macroLibraries[dep]
		return local && dep != library && used.crate.MatchString(source.text)
	})}
}

var includeCall = regexp.MustCompile(`\binclude(_\w+)?\s*!\s*[(\[{]\s*(?:"([^"\\]+)"\s*,?\s*[)\]}])?`)

func includesUnlisted(files []common.SourceFile) bool {
	return slices.ContainsFunc(files, func(file common.SourceFile) bool {
		return slices.ContainsFunc(includeCall.FindAllSubmatch(file.Content, -1), func(call [][]byte) bool {
			switch string(call[1]) {
			case "_bytes", "_str":
				return false
			case "":
				included := path.Join(path.Dir(file.Name), string(call[2]))
				return path.IsAbs(string(call[2])) || !slices.ContainsFunc(files, func(other common.SourceFile) bool { return other.Name == included })
			}
			return true
		})
	})
}

func writtenTree(pkg string, subject *rule.Rule, files []common.SourceFile, tested bool) (map[string]*FileFacts, string, error) {
	contents := make(map[string][]byte, len(files))
	names := make([]string, 0, len(files))
	for _, file := range files {
		contents[path.Join(pkg, file.Name)] = file.Content
		names = append(names, file.Name)
	}
	compiled := rule.NewRule(subject.Kind(), subject.Name())
	compiled.SetAttr("srcs", names)
	for _, attr := range []string{"crate_name", "crate_root", "use_libtest_harness"} {
		if value := subject.Attr(attr); value != nil {
			compiled.SetAttr(attr, value)
		}
	}
	if compiled.Attr("crate_root") != nil && compiled.AttrString("crate_root") == "" {
		return nil, "", errors.New("crate_root is not a plain string")
	}
	written := effectiveCrateRoot(compiled)
	if written == "" {
		return nil, "", errors.New("no file in srcs is the crate root; name it in crate_root")
	}
	name, local := common.LocalSource(pkg, written)
	root := path.Join(pkg, name)
	if _, listed := contents[root]; !local || !listed {
		return nil, "", fmt.Errorf("the crate root %s is missing, or srcs does not list it", written)
	}
	sources := newCrateSources(func(name string) ([]byte, error) { return contents[name], nil })
	sources.untested = !tested
	tree, err := sources.load(root, func(name string) bool { _, listed := contents[name]; return listed })
	return tree, root, err
}

func (h handDeps) labels(file *rule.File) []string {
	labels := h.fixedLabels(file)
	for _, item := range h.items {
		labels = append(labels, item.Value)
	}
	return labels
}

func (h handDeps) covers() bool { return h.call != nil || len(h.callsInRest) > 0 || len(h.unread) > 0 }

func aliasedDeps(aliases bzl.Expr) map[string]string {
	deps := make(map[string]string)
	for dep, name := range stringDict(aliases) {
		deps[name] = dep
	}
	return deps
}

func stringDict(e bzl.Expr) map[string]string {
	entries := make(map[string]string)
	if dict, ok := e.(*bzl.DictExpr); ok {
		for _, entry := range dict.List {
			key, literal := entry.Key.(*bzl.StringExpr)
			if value, named := entry.Value.(*bzl.StringExpr); literal && named {
				entries[key.Value] = value.Value
			}
		}
	}
	return entries
}

func (found writtenManifest) place(written *writtenImports, kind string, aliased bool) map[string]bool {
	external := make(map[string]bool)
	if found.manifest == nil {
		return external
	}
	written.crates, written.hints = make(map[string]string), make(map[string]string)
	scopes := []map[string]cargoDependency{found.manifest.normalDeps, found.manifest.devDeps}
	if kind == scriptKind {
		scopes = []map[string]cargoDependency{found.manifest.buildDeps}
	}
	placed := make(map[string]bool)
	for _, scope := range scopes {
		for name, dep := range scope {
			if placed[name] {
				continue
			}
			if kind == testKind {
				dep = found.manifest.testDependency(name)
			}
			placed[name], external[name] = true, dep.external
			written.place(name, dep, found, aliased)
		}
	}
	return external
}

func (written *writtenImports) place(name string, dep cargoDependency, found writtenManifest, aliased bool) {
	switch {
	case dep.renamed && (dep.external || dep.crate != "" && dep.crate != name):
		if !aliased {
			written.hints[name] = fmt.Sprintf("%s renames %s to it, so list the crate in deps and the name in aliases", cargoManifestFile, cmp.Or(dep.label, dep.crate))
		}
	case dep.external && dep.targeted || dep.platformConstraint() != "":
		written.hints[name] = fmt.Sprintf("%s needs it only on some platforms, so add it to deps in a select()", cargoManifestFile)
	case dep.external && found.hub.problem != nil:
		written.hints[name] = found.hub.problem.Error()
	case dep.external:
		target, locked := found.locked.label(found.hub.repo, dep)
		if !locked {
			target = "@" + found.hub.repo + "//:" + dep.label
		}
		written.crates[name] = target
	}
}

func (l *rustLang) resolveWritten(c *config.Config, ix *resolve.RuleIndex, _ *repo.RemoteCache, r *rule.Rule, raw any, from label.Label) {
	written, ok := raw.(writtenImports)
	if !ok {
		return
	}
	spec := l.adopter().ResolveSpecFor(c, r, from)
	spec.Find = func(c *config.Config, ix *resolve.RuleIndex, ref common.ImportRef) common.JSLookup {
		return written.find(c, ix, ref.Root, from)
	}
	spec.MacroKinds = []string{procMacroKind}
	spec.MacroUses = l.macroUses
	spec.WellKnown = make(map[string]string)
	for _, ref := range written.refs {
		if _, inHub := written.crates[ref.Root]; !inHub && written.hints[ref.Root] == "" && builtinCrates[ref.Root] {
			spec.WellKnown[ref.Root] = builtinLabel(c, from, ref.Root)
		}
	}
	spec.External = func(name string) ([]label.Label, string) { return l.writtenCrate(c, written, name, from) }
	refs := slices.DeleteFunc(slices.Clone(written.refs), func(ref common.ImportRef) bool {
		return ref.Optional && !l.provided(c, ix, written, spec, ref)
	})
	common.ResolveSingle(c, ix, r, common.WrapRefImportSet(refs), from, spec)
}

func (l *rustLang) provided(c *config.Config, ix *resolve.RuleIndex, written writtenImports, spec common.ResolveSpec, ref common.ImportRef) bool {
	if _, mapped := peekOverride(c, ref.Root); mapped {
		return true
	}
	if common.MatchingIgnore(c, languageName, ref.Root) != nil {
		return !spec.MarkUsed(ref.Root)
	}
	found := spec.Find(c, ix, ref)
	if found.HasOverride {
		return true
	}
	if written.declared[ref.Root] {
		return false
	}
	labels, _ := spec.External(ref.Root)
	return len(found.Matches) > 0 || len(labels) > 0 || spec.WellKnown[ref.Root] != ""
}

func (written writtenImports) find(c *config.Config, ix *resolve.RuleIndex, name string, from label.Label) common.JSLookup {
	if override, mapped := useOverride(c, name); mapped {
		return common.JSLookup{Override: override, HasOverride: true}
	}
	if common.MatchingIgnore(c, languageName, name) != nil {
		return common.JSLookup{}
	}
	enough := common.JSLookup{Override: from, HasOverride: true}
	if len(externalsNaming(from, written.listed, name, neverTaken)) > 0 {
		return enough
	}
	matches := ix.FindRulesByImportWithConfig(c, resolve.ImportSpec{Lang: languageName, Imp: name}, languageName)
	if slices.ContainsFunc(matches, func(match resolve.FindResult) bool {
		return slices.ContainsFunc(written.listed, func(dep string) bool {
			return common.CanonicalLabel(from, dep) == common.CanonicalLabel(from, match.Label.String())
		})
	}) {
		return enough
	}
	if hint := written.hints[name]; hint != "" {
		return common.JSLookup{Hint: hint}
	}
	if written.crates[name] != "" {
		return common.JSLookup{}
	}
	return common.JSLookup{Matches: matches}
}

func (l *rustLang) writtenCrate(c *config.Config, written writtenImports, name string, from label.Label) ([]label.Label, string) {
	found := []string{written.crates[name]}
	if found[0] == "" {
		found = nil
	}
	if written.noManifest {
		var err error
		if found, err = l.workspaceCrate(c, from.Pkg, name); err != nil {
			return nil, strings.TrimPrefix(err.Error(), languageName+": ")
		}
	}
	labels := make([]label.Label, len(found))
	for i, crate := range found {
		labels[i] = common.CanonicalLabel(from, crate)
	}
	return labels, ""
}
