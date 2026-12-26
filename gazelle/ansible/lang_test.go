package ansible

import (
	"os"
	"path"
	"path/filepath"
	"slices"
	"strings"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
)

type files = map[string]string

func play(tasks string) string { return "- hosts: all\n  tasks:\n" + tasks }

func TestPlaybookSniff(t *testing.T) {
	for head, want := range map[string]bool{
		"---\n- name: Site\n  hosts: all\n":            true,
		"- hosts: web\n":                               true,
		"# site\n\n- import_playbook: web.yml\n":       true,
		"- ansible.builtin.import_playbook: web.yml\n": true,
		"- name: task\n  debug:\n    msg: x\n":         false,
		"key: value\n":                                 false,
		"all:\n  hosts:\n    web:\n":                   false,
		"image: web\n  hosts: all\n":                   false,
	} {
		if got := isPlaybook([]byte(head)); got != want {
			t.Errorf("isPlaybook(%q) = %v, want %v", head, got, want)
		}
	}
}

func TestImports(t *testing.T) {
	for _, tc := range []struct {
		name  string
		rel   string
		files files
		srcs  string
		want  string
	}{
		{
			name:  "tasks in blocks and handlers",
			files: files{"site.yml": play("    - block:\n        - a.block.x:\n      rescue:\n        - a.rescue.x:\n      always:\n        - block:\n            - a.always.x:\n") + "  handlers:\n    - a.handler.x:\n  pre_tasks:\n    - a.pre.x:\n  post_tasks:\n    - a.post.x:\n"},
			srcs:  "site.yml",
			want:  "a.always a.block a.handler a.post a.pre a.rescue",
		},
		{
			name:  "actions",
			files: files{"site.yml": play("    - action: a.text.x path=/x\n    - action:\n        module: a.map.x\n    - local_action: a.local.x path=/x\n    - local_action: module=a.param.x path=/x\n")},
			srcs:  "site.yml",
			want:  "a.local a.map a.param a.text",
		},
		{
			name:  "plugins of a play",
			files: files{"site.yml": "- hosts: all\n  connection: a.conn.x\n  become_method: a.become.x\n  strategy: a.strategy.x\n  module_defaults:\n    group/a.group.x: {}\n    a.module.x: {}\n  vars:\n    ansible_network_os: a.net.x\n  tasks:\n    - ansible.builtin.debug:\n      with_a.loop.x: y\n"},
			srcs:  "site.yml",
			want:  "a.become a.conn a.group a.loop a.module a.net a.strategy",
		},
		{
			name:  "Jinja expressions are optional",
			files: files{"site.yml": play("    - debug:\n        msg: \"{{ x | a.filter.f }} {{ lookup('a.lookup.l') }} a.text.x\"\n      when: x is a.test.t\n      loop: \"{% if a.block.x %}{% endif %}\"\n")},
			srcs:  "site.yml",
			want:  "a.block? a.filter? a.lookup? a.test?",
		},
		{
			name:  "builtin names and keywords need nothing",
			files: files{"site.yml": play("    - name: x\n      ansible.builtin.copy: {}\n      become: true\n    - copy: {}\n    - ansible.legacy.setup: {}\n")},
			srcs:  "site.yml",
		},
		{
			name:  "a short name in the one collection of the play",
			files: files{"site.yml": "- hosts: all\n  collections: [ansible.builtin, a.one]\n  tasks:\n    - thing: {}\n"},
			srcs:  "site.yml",
			want:  "a.one ansible.builtin",
		},
		{
			name:  "a short name in several collections",
			files: files{"site.yml": "- hosts: all\n  collections: [a.one, a.two]\n  tasks:\n    - thing: {}\n"},
			srcs:  "site.yml",
			want:  "=thing a.one a.two",
		},
		{
			name:  "a short name in no collection",
			files: files{"site.yml": play("    - thing: {}\n")},
			srcs:  "site.yml",
			want:  "=thing",
		},
		{
			name:  "a module in library",
			files: files{"site.yml": play("    - thing: {}\n"), "library/thing.py": ""},
			srcs:  "site.yml",
		},
		{
			name:  "included files",
			files: files{"site.yml": play("    - include_tasks: tasks/a.yml\n    - ansible.builtin.import_tasks:\n        file: b.yml\n    - include_tasks: \"{{ os }}.yml\"\n    - include_vars:\n        dir: extra\n") + "  vars_files:\n    - v.yml\n    - [w.yml, gone.yml]\n", "tasks/a.yml": "- a.first.x:\n- include_tasks: c.yml\n", "tasks/b.yml": "- a.second.x:\n", "tasks/c.yml": "- a.third.x:\n", "v.yml": "x: 1\n", "w.yml": "x: 1\n", "extra/e.yml": "x: \"{{ y | a.extra.x }}\"\n"},
			srcs:  "extra/e.yml site.yml tasks/a.yml tasks/b.yml tasks/c.yml v.yml w.yml",
			want:  "a.extra? a.first a.second a.third",
		},
		{
			name:  "variables beside a playbook",
			files: files{"site.yml": play("    - ping:\n"), "group_vars/all.yml": "ansible_connection: a.conn.x\n", "host_vars/web/main.yml": "x: 1\n", "other.yml": "x: 1\n"},
			srcs:  "group_vars/all.yml host_vars/web/main.yml site.yml",
			want:  "a.conn",
		},
		{
			name:  "playbooks import playbooks",
			files: files{"site.yml": "- import_playbook: web.yml\n- import_playbook: a.books.site\n", "web.yml": play("    - a.web.x:\n")},
			srcs:  "site.yml web.yml",
			want:  "a.books a.web",
		},
		{
			name:  "a role with several documents, a vault file and a template that is no YAML",
			files: files{"tasks/main.yml": "---\n- a.one.x:\n---\n- a.two.x:\n", "vars/main.yml": "$ANSIBLE_VAULT;1.1;AES256\n616263\n", "defaults/main.yml": "key: !vault |\n  $ANSIBLE_VAULT;1.1;AES256\n  616263\n", "templates/x.yml": "{% for x in y %}\n: {{ x | a.templ.x }}\n", "meta/main.yml": "dependencies:\n  - role: common\n  - a.roles.base\n"},
			srcs:  "defaults/main.yml meta/main.yml tasks/main.yml",
			want:  "//pkg/demo/defaults/main.yml=? //pkg/demo/meta/main.yml=? //pkg/demo/vars/main.yml=? =roles/common a.one a.roles a.templ? a.two roles/a.roles.base=?",
		},
		{
			name:  "roles",
			files: files{"site.yml": "- hosts: all\n  roles:\n    - web\n    - role: a.b.db\n    - geerlingguy.docker\n    - {src: https://x.test/r.git, name: remote}\n    - listed\n  tasks:\n    - include_role:\n        name: app\n    - import_role: name=\"{{ x }}\"\n", "requirements.yml": "roles:\n  - name: listed\n"},
			srcs:  "site.yml",
			want:  "=roles/app =roles/web a.b roles/a.b.db=? roles/geerlingguy.docker=? roles/listed=? roles/remote=?",
		},
		{
			name:  "merge keys and aliases that contain themselves",
			files: files{"site.yml": "- hosts: all\n  tasks:\n    - &base\n      a.base.x: {}\n    - <<: *base\n      when: true\n  vars: &v\n    self: *v\n"},
			srcs:  "site.yml",
			want:  "a.base",
		},
		{
			name:  "a collection",
			files: files{"galaxy.yml": "namespace: my\nname: coll\ndependencies:\n  a.dep: '*'\n", "meta/runtime.yml": "plugin_routing:\n  modules:\n    old:\n      redirect: a.new.x\n"},
			srcs:  "galaxy.yml meta/runtime.yml",
			want:  "a.dep? a.new?",
		},
		{
			name:  "the inside of a role is no package of its own",
			rel:   "pkg/demo/tasks",
			files: files{"tasks/main.yml": "- a.one.x:\n"},
		},
		{
			name:  "plain YAML",
			files: files{"config.yml": "a.b.c: 1\n"},
		},
	} {
		t.Run(tc.name, func(t *testing.T) {
			rel, tree := "pkg/demo", files{}
			for name, content := range tc.files {
				tree[path.Join(rel, name)] = content
			}
			if tc.rel != "" {
				rel = tc.rel
			}
			var regular []string
			for name := range tree {
				if path.Dir(name) == rel {
					regular = append(regular, path.Base(name))
				}
			}
			slices.Sort(regular)
			lang := NewLanguage()
			result := lang.GenerateRules(fixture.Args(t, rel, tree, regular))
			fixture.WantRefusals(t, lang, nil)
			var srcs, got []string
			for i, r := range result.Gen {
				srcs = append(srcs, r.AttrStrings("srcs")...)
				for _, ref := range common.MustAs[common.RefImportSet](result.Imports[i]).Refs {
					got = append(got, describe(ref))
				}
			}
			slices.Sort(got)
			if strings.Join(srcs, " ") != tc.srcs {
				t.Errorf("srcs = %q, want %q", srcs, tc.srcs)
			}
			if strings.Join(got, " ") != tc.want {
				t.Errorf("imports = %q, want %q", got, tc.want)
			}
		})
	}
}

func describe(ref common.ImportRef) string {
	switch {
	case ref.Relative && ref.Optional:
		return ref.Root + "=?"
	case ref.Relative:
		return "=" + ref.Root
	case ref.Optional:
		return ref.Root + "?"
	}
	return ref.Root
}

func TestUnreadableYAMLIsReported(t *testing.T) {
	const broken = "namespace: [\n"
	for _, tc := range []struct {
		name, build string
		files       files
		want        string
	}{
		{
			name:  "a playbook",
			files: files{"site.yml": "- hosts: all\n  tasks: [\n"},
			want:  "site.yml is not valid YAML: ",
		},
		{
			name:  "a galaxy.yml on a first run",
			files: files{"galaxy.yml": broken},
			want:  "galaxy.yml is not valid YAML: ",
		},
		{
			name:  "a galaxy.yml that a library lists",
			build: "ansible_library(\n    name = \"ansible\",\n    srcs = [\"galaxy.yml\"],\n)\n",
			files: files{"galaxy.yml": broken},
			want:  "galaxy.yml is not valid YAML: ",
		},
		{
			name:  "a requirements.yml",
			files: files{"requirements.yml": "roles: [\n", "site.yml": "- hosts: all\n  roles: [web]\n"},
			want:  "requirements.yml is not valid YAML: ",
		},
	} {
		t.Run(tc.name, func(t *testing.T) {
			wantRefusal(t, tc.build, tc.files, nil, tc.want)
		})
	}
}

func wantRefusal(t *testing.T, build string, content files, prepare func(dir string) error, want string) {
	t.Helper()
	const rel = "pkg/demo"
	tree := files{path.Join(rel, "BUILD.bazel"): build}
	for name, text := range content {
		tree[path.Join(rel, name)] = text
	}
	args := fixture.Args(t, rel, tree, nil)
	if prepare != nil {
		if err := prepare(args.Dir); err != nil {
			t.Fatal(err)
		}
	}
	entries, err := os.ReadDir(args.Dir)
	if err != nil {
		t.Fatal(err)
	}
	for _, entry := range entries {
		if !entry.IsDir() {
			args.RegularFiles = append(args.RegularFiles, entry.Name())
		}
	}
	args.File, err = rule.LoadData(filepath.Join(args.Dir, "BUILD.bazel"), rel, []byte(build))
	if err != nil {
		t.Fatal(err)
	}
	lang := NewLanguage()
	result := lang.GenerateRules(args)
	if len(result.Gen)+len(result.Empty) != 0 {
		t.Errorf("generated %d rules and removed %d, want none", len(result.Gen), len(result.Empty))
	}
	fixture.WantRefusals(t, lang, []string{want})
}

func TestRerun(t *testing.T) {
	for _, tc := range []struct {
		name, build string
		steps       []fixture.Step
	}{
		{
			name: "a deleted file leaves srcs and an added one joins",
			steps: []fixture.Step{
				{Write: files{"tasks/main.yml": "- ping:\n", "vars/main.yml": "x: 1\n"}, Want: files{"ansible.srcs": `["tasks/main.yml","vars/main.yml"]`}},
				{Write: files{"handlers/main.yml": "- ping:\n"}, Remove: []string{"vars/main.yml"}, Want: files{"ansible.srcs": `["handlers/main.yml","tasks/main.yml"]`}},
			},
		},
		{
			name:  "a written library keeps its files",
			build: "ansible_library(\n    name = \"mine\",\n    srcs = [\"a.yml\"],\n)\n",
			steps: []fixture.Step{
				{Write: files{"a.yml": play("    - ping:\n"), "b.yml": play("    - ping:\n")}, Want: files{"mine.srcs": `["a.yml"]`, "ansible.srcs": `["b.yml"]`}},
			},
		},
	} {
		t.Run(tc.name, func(t *testing.T) { fixture.Rerun(t, NewLanguage, tc.build, tc.steps...) })
	}
	t.Run("resolve lines and the deps they give stay", func(t *testing.T) {
		const directive = "# gazelle:resolve ansible vendor.tools //vendor:tools\n"
		merged := fixture.CheckMergedDeps(t, NewLanguage, files{"site.yml": play("    - vendor.tools.x:\n")}, directive, `["//vendor:tools"]`)
		if !strings.Contains(merged, directive) {
			t.Errorf("%q is gone from\n%s", directive, merged)
		}
	})
}

func TestLockedCollections(t *testing.T) {
	fixture.CheckLockedImports(t, NewLanguage(), fixture.LockedImports{
		Kind:    LibraryKind,
		Lock:    common.LockName(ecosystem),
		Content: `{"ecosystem": "ansible", "packages": [{"name": "ansible.posix", "provides": ["ansible.posix"]}]}`,
		Imports: common.WrapImportSet([]string{"ansible.builtin", "ansible.posix"}),
		Deps:    "@ansible_collections//ansible.posix",
	})
}
