package ocaml

import (
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
)

const (
	ppxKind       = "ocaml_ppx"
	ppxAttr       = "ppx"
	ppxArgsAttr   = "ppx_args"
	librariesAttr = "libraries"
	driverSuffix  = "_driver"
	ppxImport     = "ppx "
)

type ppx struct {
	libraries, args []string
}

type pass struct {
	modules []sexp
	ppx     ppx
	opens   []string
}

func (s sexp) ppx() ppx {
	preprocess, _ := s.field("preprocess")
	if len(preprocess) != 1 || preprocess[0].head() != "pps" {
		return ppx{}
	}
	var read ppx
	flags := false
	for _, item := range preprocess[0].list[1:] {
		switch {
		case !item.leaf || strings.Contains(item.atom, "%{"):
			return ppx{}
		case flags:
			read.args = append(read.args, item.atom)
		case item.atom == "--":
			flags = true
		case strings.HasPrefix(item.atom, "-"):
			read.args = append(read.args, item.atom)
		default:
			read.libraries = append(read.libraries, item.atom)
		}
	}
	return read
}

func (d *dunePackage) pass(module string) pass {
	var rest pass
	for _, pass := range d.passes {
		if pass.modules == nil {
			rest = pass
		} else if holds(pass.modules, module) {
			return pass
		}
	}
	return rest
}

func (s sexp) words() []string {
	if s.leaf {
		return []string{s.atom}
	}
	var words []string
	for _, item := range s.list {
		words = append(words, item.words()...)
	}
	return words
}

func (s sexp) opens() []string {
	flags, _ := s.field("flags")
	words := sexp{list: flags}.words()
	var opens []string
	for i := 0; i+1 < len(words); i++ {
		if words[i] == "-open" && !strings.Contains(words[i+1], "%{") {
			opens = append(opens, words[i+1])
		}
	}
	return opens
}

func (p ppx) packages() []string {
	var packages []string
	for _, library := range p.libraries {
		if pkg, _, _ := strings.Cut(library, "."); !slices.Contains(packages, pkg) {
			packages = append(packages, pkg)
		}
	}
	return packages
}

func (p ppx) imports() []common.ImportRef {
	var refs []common.ImportRef
	for _, pkg := range p.packages() {
		refs = append(refs, common.ImportRef{Root: ppxImport + pkg})
	}
	return refs
}

func driverName(libraries []string) string {
	return strings.NewReplacer(".", "_", "-", "_").Replace(strings.Join(libraries, "_")) + driverSuffix
}

func generatedDriver(r *rule.Rule) bool {
	return r.Kind() == ppxKind && r.Name() == driverName(r.AttrStrings(librariesAttr))
}

type drivers struct {
	args  language.GenerateArgs
	dune  *dunePackage
	rules []*rule.Rule
}

func (d *drivers) use(r, old *rule.Rule, src source) ppx {
	built := d.dune != nil && d.dune.builds(src.stem)
	var used ppx
	if built {
		used = d.dune.pass(moduleName(r, src.stem)).ppx
	}
	if len(used.libraries) == 0 || slices.ContainsFunc(used.packages(), func(pkg string) bool {
		return len(common.LockedPackage(d.args.Config, ecosystem, pkg)) == 0
	}) {
		used = ppx{}
	}
	if old != nil && old.Attr(ppxAttr) != nil && !(built && d.generated(old)) {
		keepPpx(r, old)
		return used
	}
	if len(used.libraries) > 0 {
		r.SetAttr(ppxAttr, ":"+d.driver(used.libraries))
	}
	if len(used.args) > 0 {
		r.SetAttr(ppxArgsAttr, used.args)
	}
	return used
}

func keepPpx(r, old *rule.Rule) {
	for _, attr := range []string{ppxAttr, ppxArgsAttr} {
		if written := old.Attr(attr); written != nil {
			r.SetAttr(attr, written)
		}
	}
}

func (d *drivers) names(user, driver *rule.Rule) bool {
	name, local := common.LocalSource(d.args.Rel, user.AttrString(ppxAttr))
	return local && name == driver.Name()
}

func (d *drivers) generated(user *rule.Rule) bool {
	return slices.ContainsFunc(existingRules(d.args), func(r *rule.Rule) bool { return generatedDriver(r) && d.names(user, r) })
}

func (d *drivers) kept(driver *rule.Rule, renewed []*rule.Rule) bool {
	return slices.ContainsFunc(existingRules(d.args), func(user *rule.Rule) bool {
		return d.names(user, driver) && !slices.ContainsFunc(renewed, func(r *rule.Rule) bool {
			return r.Kind() == user.Kind() && r.Name() == user.Name()
		})
	})
}

func (d *drivers) driver(libraries []string) string {
	links := func(r *rule.Rule) bool {
		return r.Kind() == ppxKind && slices.Equal(r.AttrStrings(librariesAttr), libraries)
	}
	name := driverName(libraries)
	existing := existingRules(d.args)
	if i := slices.IndexFunc(existing, func(r *rule.Rule) bool { return links(r) && r.Name() != name }); i >= 0 {
		return existing[i].Name()
	}
	if !slices.ContainsFunc(d.rules, links) {
		r := rule.NewRule(ppxKind, name)
		r.SetAttr(librariesAttr, libraries)
		d.rules = append(d.rules, r)
	}
	return name
}
