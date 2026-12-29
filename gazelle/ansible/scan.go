package ansible

import (
	"cmp"
	"errors"
	"io/fs"
	"maps"
	"os"
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
	"go.yaml.in/yaml/v3"
)

type fileKind string

const (
	playbookFile fileKind = "playbook"
	tasksFile    fileKind = "tasks"
	varsFile     fileKind = "vars"
	metaFile     fileKind = "meta"
	runtimeFile  fileKind = "runtime"
	galaxyKind   fileKind = "galaxy"
)

type scope struct {
	file        string
	bases       []string
	collections []string
}

func (sc scope) with(collections *yaml.Node) scope {
	if collections != nil {
		sc.collections = textsOf(collections)
	}
	return sc
}

func (sc scope) key() string { return strings.Join(sc.collections, ",") }

type fileVisit struct {
	file  string
	kind  fileKind
	scope string
}

type nodeVisit struct {
	node  *yaml.Node
	scope string
}

type expressionVisit struct {
	node *yaml.Node
	bare bool
}

type scanner struct {
	args        language.GenerateArgs
	kinds       map[string]rule.KindInfo
	rep         common.Reporter
	listed      map[string]bool
	srcs        map[string]bool
	refs        map[string]common.ImportRef
	hints       map[string]string
	files       map[fileVisit]scope
	nodes       map[nodeVisit]bool
	expressions map[expressionVisit]bool
	broken      map[string]bool
	failed      bool
	partial     bool
}

func newScanner(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep common.Reporter) *scanner {
	return &scanner{
		args:  args,
		kinds: kinds,
		rep:   rep,
		listed: common.FileOwners(args, kinds).Where(func(o common.Owner) bool {
			return o.Ours() && o.Kind == LibraryKind && o.Name != targetName && o.Attr == "srcs"
		}),
		srcs:        map[string]bool{},
		refs:        map[string]common.ImportRef{},
		hints:       map[string]string{},
		files:       map[fileVisit]scope{},
		nodes:       map[nodeVisit]bool{},
		expressions: map[expressionVisit]bool{},
		broken:      map[string]bool{},
	}
}

func (s *scanner) imports() []common.ImportRef {
	refs := make([]common.ImportRef, 0, len(s.refs))
	for _, root := range slices.Sorted(maps.Keys(s.refs)) {
		refs = append(refs, s.refs[root])
	}
	return refs
}

func (s *scanner) sources() []string {
	srcs := make([]string, 0, len(s.srcs))
	for _, file := range slices.Sorted(maps.Keys(s.srcs)) {
		srcs = append(srcs, s.local(file))
	}
	return srcs
}

func (s *scanner) playbookSources() []string {
	found := map[string]bool{}
	for visit := range s.files {
		if visit.kind == playbookFile && s.srcs[visit.file] {
			found[s.local(visit.file)] = true
		}
	}
	return slices.Sorted(maps.Keys(found))
}

func (s *scanner) local(file string) string {
	if s.args.Rel == "" {
		return file
	}
	return strings.TrimPrefix(file, s.args.Rel+"/")
}

func (s *scanner) add(ref common.ImportRef, hint string) {
	ref.Spec = ref.Root
	if have, ok := s.refs[ref.Root]; ok {
		ref.Optional = ref.Optional && have.Optional
	}
	s.refs[ref.Root] = ref
	if hint != "" {
		s.hints[ref.Root] = hint
	}
}

func (s *scanner) collection(name string) { s.add(common.ImportRef{Root: name}, "") }

func (s *scanner) mention(name string) { s.add(common.ImportRef{Root: name, Optional: true}, "") }

func (s *scanner) link(file string) {
	s.add(common.ImportRef{Root: pathPrefix + file, Relative: true, Optional: true}, "")
}

func (s *scanner) plugin(name string) {
	if collection := collectionOf(name); collection != "" {
		s.collection(collection)
	}
}

func (s *scanner) fail(format string, args ...any) {
	s.failed = true
	s.rep.Fail(common.InPackage(s.args.Rel), languageName+": %s: "+format, append([]any{s.args.Rel}, args...)...)
}

func (s *scanner) unreadable(file string, err error) {
	if s.broken[file] {
		return
	}
	s.broken[file] = true
	if _, ok := errors.AsType[*fs.PathError](err); ok {
		s.fail("read %s: %v", s.local(file), err)
		return
	}
	s.fail("%s is not valid YAML: %v; fix it, or leave it out with # gazelle:exclude", file, err)
}

func (s *scanner) manifest(file string, err error) {
	if err != nil && !common.Excluded(s.args.Config, file) {
		s.unreadable(file, err)
	}
}

func (s *scanner) walk(dir string, nested bool, visit func(file string)) {
	c := s.args.Config
	skipped := func(dir string) bool {
		return common.Excluded(c, dir) || !nested && dir != s.args.Rel && common.IsPackage(c, dir)
	}
	if !common.Exists(c, dir) || common.IsFile(c, dir) || skipped(dir) {
		return
	}
	err := common.WalkFollow(os.DirFS(repoPath(c, dir)), ".", func(name string, isDir bool) error {
		file := path.Join(dir, name)
		switch {
		case isDir && (strings.HasPrefix(path.Base(name), ".") || skipped(file)):
			return fs.SkipDir
		case !isDir && !common.Excluded(c, file):
			visit(file)
		}
		return nil
	})
	if err != nil {
		s.fail("read %s: %v", dir, err)
	}
}

func (s *scanner) discover() {
	c, rel := s.args.Config, s.args.Rel
	if _, _, ok := roleOf(c, path.Join(rel, "main.yml")); ok {
		if s.args.File != nil {
			s.walk(rel, false, s.start)
		}
		return
	}
	role := isRole(c, rel)
	if role {
		for _, sub := range roleDirs {
			s.walk(path.Join(rel, sub), false, s.start)
		}
	}
	playbooks := s.playbooks()
	for _, name := range playbooks {
		s.start(path.Join(rel, name))
	}
	if len(playbooks) > 0 {
		s.walk(path.Join(rel, "group_vars"), false, s.start)
		s.walk(path.Join(rel, "host_vars"), false, s.start)
	}
	if role || len(playbooks) > 0 {
		s.walk(path.Join(rel, templatesDir), true, s.template)
	}
	local := collectionAt(c, rel)
	if local.dir == rel || role || len(playbooks) > 0 {
		s.manifest(path.Join(local.dir, galaxyFile), local.err)
	}
	if local.name != "" && local.dir == rel {
		s.start(path.Join(rel, galaxyFile))
		if runtime := path.Join(rel, runtimeSource); common.IsFile(c, runtime) {
			s.start(runtime)
		}
	}
}

func (s *scanner) followListed() {
	from := newScanner(s.args, s.kinds, s.rep)
	from.listed = nil
	for _, name := range slices.Sorted(maps.Keys(s.listed)) {
		if file := path.Join(s.args.Rel, name); !common.Excluded(s.args.Config, file) {
			from.start(file)
		}
	}
	s.failed = s.failed || from.failed
	visits := slices.SortedFunc(maps.Keys(from.files), func(a, b fileVisit) int {
		return cmp.Or(cmp.Compare(a.file, b.file), cmp.Compare(a.kind, b.kind), cmp.Compare(a.scope, b.scope))
	})
	for _, visit := range visits {
		if s.owns(visit.file) {
			s.read(visit.file, visit.kind, from.files[visit])
		}
	}
}

func (s *scanner) playbooks() []string {
	if slices.Contains(strings.Split(s.args.Rel, "/"), templatesDir) {
		return nil
	}
	var out []string
	for _, name := range s.args.RegularFiles {
		if strings.Contains(name, "/") || !isYAML(name) || s.listed[name] {
			continue
		}
		head, err := common.ReadHead(filepath.Join(s.args.Dir, name), sniffBytes)
		switch {
		case err == nil && isPlaybook(head):
			out = append(out, name)
		case err == nil && s.lists(name):
			s.parses(path.Join(s.args.Rel, name))
		case err != nil && (s.lists(name) || !errors.Is(err, fs.ErrNotExist)):
			s.unreadable(path.Join(s.args.Rel, name), err)
		}
	}
	return common.Placeable(s.args, s.kinds, out)
}

func (s *scanner) parses(file string) {
	content, err := common.ReadOptional(repoPath(s.args.Config, file))
	if err == nil && !isVaulted(content) {
		_, err = parseDocuments(content)
	}
	if err != nil {
		s.unreadable(file, err)
	}
}

func (s *scanner) lists(name string) bool {
	existing := common.ExistingRule(s.args.File, LibraryKind, targetName)
	return existing != nil && slices.Contains(common.ListedFiles(s.args, existing, "srcs"), name)
}

func (s *scanner) start(file string) {
	if !isYAML(file) {
		return
	}
	c := s.args.Config
	sc := scope{bases: []string{s.args.Rel}}
	if role, sub, ok := roleOf(c, file); ok {
		sc = s.roleScope(role)
		if file == primaryMain(c, role) {
			for _, dir := range roleDirs {
				if main := roleMain(c, role, dir); main != "" && main != file {
					s.link(main)
				}
			}
		}
		s.read(file, roleKind(sub, file), sc)
		return
	}
	s.read(file, s.kindOf(file), sc)
}

func (s *scanner) roleScope(role string) scope {
	sc := scope{bases: []string{role, s.args.Rel}}
	content, err := common.ReadOptional(repoPath(s.args.Config, roleMain(s.args.Config, role, "meta")))
	if err != nil {
		return sc
	}
	docs, err := parseDocuments(content)
	if err != nil {
		return sc
	}
	for _, doc := range docs {
		sc = sc.with(valueOf(doc, "collections"))
	}
	return sc
}

func roleKind(sub, file string) fileKind {
	switch {
	case sub == "tasks" || sub == "handlers":
		return tasksFile
	case sub == "meta" && strings.HasPrefix(path.Base(file), "main."):
		return metaFile
	}
	return varsFile
}

func (s *scanner) kindOf(file string) fileKind {
	if local := collectionAt(s.args.Config, path.Dir(file)); local.name != "" {
		switch file {
		case path.Join(local.dir, galaxyFile):
			return galaxyKind
		case path.Join(local.dir, runtimeSource):
			return runtimeFile
		}
	}
	if head, err := common.ReadHead(repoPath(s.args.Config, file), sniffBytes); err == nil && isPlaybook(head) {
		return playbookFile
	}
	if parts := strings.Split(path.Dir(file), "/"); slices.Contains(parts, "tasks") || slices.Contains(parts, "handlers") {
		return tasksFile
	}
	return varsFile
}

func (s *scanner) owns(file string) bool {
	c, rel := s.args.Config, s.args.Rel
	name := s.local(file)
	if !isYAML(file) || s.listed[name] || common.Excluded(c, file) || rel != "" && name == file {
		return false
	}
	for dir := range common.Parents(file) {
		if dir == rel {
			break
		}
		if common.IsPackage(c, dir) {
			return false
		}
	}
	return true
}

func (s *scanner) read(file string, kind fileKind, sc scope) {
	sc.file = file
	visit := fileVisit{file, kind, sc.key()}
	if _, seen := s.files[visit]; seen {
		return
	}
	s.files[visit] = sc
	c := s.args.Config
	content, err := common.ReadOptional(repoPath(c, file))
	if err != nil {
		s.unreadable(file, err)
		return
	}
	if content == nil || isVaulted(content) {
		s.partial = true
		return
	}
	if s.owns(file) {
		s.srcs[file] = true
	} else {
		s.link(file)
		if _, _, inRole := roleOf(c, file); inRole || isPlaybook(content) {
			return
		}
	}
	docs, err := parseDocuments(content)
	if err != nil {
		s.unreadable(file, err)
		return
	}
	for _, doc := range docs {
		s.expression(doc, false)
		switch kind {
		case playbookFile:
			s.playbook(doc, sc)
		case tasksFile:
			s.tasks(doc, sc)
		case metaFile:
			s.meta(doc, sc)
		case runtimeFile:
			s.redirects(doc)
		case galaxyKind:
			for _, e := range entriesOf(valueOf(doc, "dependencies")) {
				s.mention(e.key)
			}
		case varsFile:
		}
	}
}

func (s *scanner) template(file string) {
	content, err := common.ReadOptional(repoPath(s.args.Config, file))
	if err != nil {
		s.unreadable(file, err)
		return
	}
	for _, collection := range expressionNames(string(content), false) {
		s.mention(collection)
	}
}

var bareExpressions = []string{"break_when", "changed_when", "failed_when", "that", "until", "var", "when"}

var pluginVariables = []string{"ansible_become_method", "ansible_connection", "ansible_network_os"}

func (s *scanner) expression(n *yaml.Node, bare bool) {
	n = target(n)
	if n == nil || s.expressions[expressionVisit{n, bare}] {
		return
	}
	s.expressions[expressionVisit{n, bare}] = true
	switch n.Kind {
	case yaml.ScalarNode:
		for _, collection := range expressionNames(n.Value, bare) {
			s.mention(collection)
		}
	case yaml.MappingNode:
		for i := 0; i+1 < len(n.Content); i += 2 {
			key, value := textOf(n.Content[i]), n.Content[i+1]
			s.expression(n.Content[i], false)
			s.expression(value, bare || slices.Contains(bareExpressions, key))
			if slices.Contains(pluginVariables, key) {
				s.plugin(textOf(value))
			}
		}
	case yaml.SequenceNode, yaml.DocumentNode:
		for _, item := range n.Content {
			s.expression(item, bare)
		}
	case yaml.AliasNode:
	}
}

func (s *scanner) redirects(n *yaml.Node) {
	for _, e := range entriesOf(n) {
		if e.key == "redirect" {
			if collection := collectionOf(textOf(e.value)); collection != "" {
				s.mention(collection)
			}
		} else {
			s.redirects(e.value)
		}
	}
}

func (s *scanner) meta(doc *yaml.Node, sc scope) {
	s.scopeCollections(sc)
	for _, dependency := range itemsOf(valueOf(doc, "dependencies")) {
		s.role(dependency, sc)
	}
}

func (s *scanner) scopeCollections(sc scope) {
	for _, name := range sc.collections {
		if collectionName.MatchString(name) {
			s.collection(name)
		}
	}
}

func (s *scanner) playbook(doc *yaml.Node, sc scope) {
	for _, play := range itemsOf(doc) {
		inner := sc.with(valueOf(play, "collections"))
		s.scopeCollections(inner)
		for _, e := range entriesOf(play) {
			switch key := withoutBuiltin(e.key); key {
			case "import_playbook":
				s.importPlaybook(textOf(e.value), inner)
			case "roles":
				for _, role := range itemsOf(e.value) {
					s.role(role, inner)
				}
			case "pre_tasks", "tasks", "post_tasks", "handlers":
				s.tasks(e.value, inner)
			case "vars_files":
				for _, item := range itemsOf(e.value) {
					for _, name := range textsOf(item) {
						s.include(name, "vars", varsFile, inner)
					}
				}
			case "strategy":
				s.plugin(textOf(e.value))
			default:
				s.keyword(key, e.value)
			}
		}
	}
}

func (s *scanner) importPlaybook(name string, sc scope) {
	switch {
	case isYAML(name):
		s.include(name, "playbooks", playbookFile, sc)
	case isTemplated(name):
		s.partial = true
	default:
		s.plugin(name)
	}
}

func (s *scanner) keyword(key string, value *yaml.Node) {
	switch key {
	case "connection", "become_method":
		s.plugin(textOf(value))
	case "module_defaults":
		for _, e := range entriesOf(value) {
			s.plugin(strings.TrimPrefix(e.key, "group/"))
		}
	}
}

func (s *scanner) tasks(n *yaml.Node, sc scope) {
	visit := nodeVisit{target(n), sc.file + "\x00" + sc.key()}
	if s.nodes[visit] {
		return
	}
	s.nodes[visit] = true
	for _, task := range itemsOf(n) {
		own := valueOf(task, "collections")
		inner := sc.with(own)
		if own != nil {
			s.scopeCollections(inner)
		}
		for _, e := range entriesOf(task) {
			switch {
			case e.key == "block" || e.key == "rescue" || e.key == "always":
				s.tasks(e.value, inner)
			case e.key == "action" || e.key == "local_action":
				s.action(e.value, inner)
			case isTaskKeyword(e.key):
				s.keyword(e.key, e.value)
			case strings.HasPrefix(e.key, "with_"):
				s.plugin(strings.TrimPrefix(e.key, "with_"))
			default:
				s.module(e.key, paramsOf(e.value), inner)
			}
		}
	}
}

func (s *scanner) action(n *yaml.Node, sc scope) {
	if text := textOf(n); text != "" {
		name, rest, _ := strings.Cut(strings.TrimSpace(text), " ")
		if module, ok := strings.CutPrefix(name, "module="); ok {
			name = module
		}
		s.module(name, paramsOf(&yaml.Node{Kind: yaml.ScalarNode, Value: rest}), sc)
		return
	}
	params := paramsOf(n)
	s.module(params["module"], params, sc)
}

func (s *scanner) module(name string, params map[string]string, sc scope) {
	if collection := collectionOf(name); collection != "" && !isBuiltinCollection(collection) {
		s.collection(collection)
		return
	}
	s.partial = s.partial || isTemplated(name)
	base := withoutBuiltin(name)
	switch base {
	case "include_tasks", "import_tasks", "include":
		s.include(firstOf(params, "file", plainParam), "tasks", tasksFile, sc)
	case "include_role", "import_role":
		s.namedRole(params["name"], "", sc)
	case "include_vars":
		s.includeVars(params, sc)
	}
	if base == name && !isBuiltinModule(name) && shortName.MatchString(name) {
		s.shortModule(name, sc)
	}
}

func firstOf(params map[string]string, keys ...string) string {
	for _, key := range keys {
		if params[key] != "" {
			return params[key]
		}
	}
	return ""
}

func (s *scanner) shortModule(name string, sc scope) {
	c := s.args.Config
	for dir := range common.Parents(sc.file) {
		if hasPlugin(c, path.Join(dir, "library"), name) || hasPlugin(c, path.Join(dir, "action_plugins"), name) {
			return
		}
	}
	if local := collectionAt(c, path.Dir(sc.file)); local.hasModule(c, name) {
		s.collection(local.name)
		return
	}
	var found []string
	for _, collection := range sc.collections {
		if collectionName.MatchString(collection) && !isBuiltinCollection(collection) && !slices.Contains(found, collection) {
			found = append(found, collection)
		}
	}
	hint := "write the full name of the module, or list its collection under collections:"
	switch len(found) {
	case 0:
	case 1:
		s.collection(found[0])
		return
	default:
		hint = "collections: lists " + strings.Join(found, " and ") + ", so write the full name of the module, such as " + found[0] + "." + name
	}
	s.add(common.ImportRef{Root: name, Relative: true}, hint)
}

func (s *scanner) find(name, sub string, sc scope, matches func(file string) bool) string {
	if name == "" || isTemplated(name) || path.IsAbs(name) {
		s.partial = s.partial || name != ""
		return ""
	}
	dirs := []string{path.Dir(sc.file)}
	for _, base := range sc.bases {
		dirs = append(dirs, path.Join(base, sub), base)
	}
	for _, dir := range dirs {
		if file := path.Join(dir, name); file != ".." && !strings.HasPrefix(file, "../") && matches(file) {
			return file
		}
	}
	s.partial = true
	return ""
}

func (s *scanner) isFile(file string) bool { return common.IsFile(s.args.Config, file) }

func (s *scanner) isDir(file string) bool {
	return common.Exists(s.args.Config, file) && !s.isFile(file)
}

func (s *scanner) include(name, sub string, kind fileKind, sc scope) {
	if file := s.find(name, sub, sc, s.isFile); file != "" && isYAML(file) {
		s.read(file, kind, sc)
	}
}

func (s *scanner) includeVars(params map[string]string, sc scope) {
	s.include(firstOf(params, "file", plainParam), "vars", varsFile, sc)
	if dir := s.find(params["dir"], "vars", sc, s.isDir); dir != "" {
		s.walk(dir, true, func(file string) {
			if isYAML(file) {
				s.read(file, varsFile, sc)
			}
		})
	}
}

func (s *scanner) role(n *yaml.Node, sc scope) {
	if name := textOf(n); name != "" {
		name, _, _ = strings.Cut(name, ",")
		s.namedRole(name, "", sc)
		return
	}
	params := paramsOf(n)
	s.namedRole(firstOf(params, "role", "name", "src"), params["src"], sc)
	for _, e := range entriesOf(n) {
		s.keyword(e.key, e.value)
	}
}

func (s *scanner) namedRole(name, src string, sc scope) {
	if name == "" || isTemplated(name) || strings.Contains(name, ":") {
		s.partial = s.partial || isTemplated(name)
		return
	}
	if collection := collectionOf(name); collection != "" {
		s.collection(collection)
		s.add(common.ImportRef{Root: rolesPrefix + name, Relative: true, Optional: true}, "")
		return
	}
	c := s.args.Config
	optional := src != "" || collectionName.MatchString(strings.ReplaceAll(strings.ToLower(name), "-", "_"))
	for _, collection := range sc.collections {
		if collectionName.MatchString(collection) && !isBuiltinCollection(collection) {
			optional = true
			s.add(common.ImportRef{Root: rolesPrefix + collection + "." + name, Relative: true, Optional: true}, "")
		}
	}
	root := rolesPrefix + path.Clean(name)
	if dir := s.roleDir(name, sc); dir != "" {
		optional = !isRole(c, dir) || common.Excluded(c, dir)
		if strings.Contains(name, "/") {
			root = pathPrefix + dir
		}
	} else if !optional {
		optional = s.required(name)
	}
	s.add(common.ImportRef{Root: root, Relative: true, Optional: optional}, "add the role to a roles directory, or list it under roles: in requirements.yml")
}

func (s *scanner) required(role string) bool {
	found := false
	for _, list := range requiredRoles(s.args.Config, s.args.Rel) {
		s.manifest(list.file, list.err)
		found = found || slices.Contains(list.names, role)
	}
	return found
}

func (s *scanner) roleDir(name string, sc scope) string {
	if strings.Contains(name, "/") {
		if dir := s.find(name, "roles", sc, s.isDir); dir != "" {
			return dir
		}
	}
	for dir := range common.Ancestors(s.args.Rel) {
		for _, candidate := range []string{path.Join(dir, "roles", name), path.Join(dir, name)} {
			if !strings.HasPrefix(candidate, "..") && s.isDir(candidate) {
				return candidate
			}
		}
	}
	return ""
}
