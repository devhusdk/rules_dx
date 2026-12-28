package ownership

import (
	"fmt"
	"path/filepath"
	"slices"
	"strings"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/merger"
	"github.com/bazelbuild/bazel-gazelle/resolve"
)

func resolved(t *testing.T, args language.GenerateArgs, build string, refusals ...string) *rule.File {
	t.Helper()
	file, err := rule.LoadData(filepath.Join(args.Dir, "BUILD.bazel"), args.Rel, []byte(build))
	if err != nil {
		t.Fatal(err)
	}
	args.File = file
	lang := NewLanguage()
	result := fixture.GenerateAndFinish(lang, args)
	fixture.WantRefusals(t, lang, refusals)
	merger.MergeFile(file, result.Empty, result.Gen, merger.PreResolve, lang.Kinds(), nil)
	index := resolve.NewRuleIndex(func(*rule.Rule, string) resolve.Resolver { return lang })
	index.Finish()
	for i, r := range result.Gen {
		lang.Resolve(args.Config, index, nil, r, result.Imports[i], label.New("", args.Rel, r.Name()))
	}
	merger.MergeFile(file, result.Empty, result.Gen, merger.PostResolve, lang.Kinds(), nil)
	return file
}

func TestGeneratedGroups(t *testing.T) {
	for _, group := range []struct {
		fileGroup
		kind, target, user, member, unnamed string
		naming                              string
		refusals                            []string
	}{
		{fileGroup: linkedFiles, kind: markdownKind, target: markdownName, user: "user.md", member: "a.txt", unnamed: "none", naming: "[a](%s)"},
		{fileGroup: schemaFiles, kind: "json_library", target: "json_files", user: "user.json", member: "a.json", unnamed: "{}", naming: `{"$schema": "%s"}`, refusals: []string{"ownership: user: read user.json: "}},
		{fileGroup: importedFiles, kind: typescriptLibraryKind, target: "user", user: "user.ts", member: "a.css", unnamed: "export {};", naming: `import "%s";`},
	} {
		written := fmt.Sprintf("%s(name = %q, %s = [%q])", group.fileGroup.kind, group.name, filesAttr(group.fileGroup.kind), group.member)
		library := func(name, entry string) string {
			return fmt.Sprintf("%s(name = %q, srcs = [%q], %s = [%q])", group.kind, name, group.user, group.attr, entry)
		}
		groupLabel := "//named:" + group.name
		naming := fmt.Sprintf(group.naming, "../named/"+group.member)
		for _, tc := range []struct {
			name, build, userBuild string
			userFile               string
			ownFile                string
			unreadable, kept       bool
			planned                bool
		}{
			{name: "created", userFile: naming, kept: true, planned: true},
			{name: "kept", build: written, userBuild: library(group.target, groupLabel), userFile: naming, kept: true, planned: true},
			{name: "no longer named", build: written, userBuild: library(group.target, groupLabel), userFile: group.unnamed},
			{name: "named by a target written by hand", build: written, userBuild: library("config", "//named:"+group.member), userFile: naming, planned: true},
			{name: "used by a target written by hand", build: written, userBuild: library("config", groupLabel), userFile: naming, kept: true, planned: true},
			{name: "used by hand in its own package", build: written + "\n" + library("config", ":"+group.name), ownFile: fmt.Sprintf(group.naming, group.member), kept: true},
			{name: "user cannot be read", build: written, userBuild: library(group.target, groupLabel), userFile: naming, unreadable: true, kept: true, planned: true},
			{name: "user written by hand cannot be read", build: written, userBuild: library("config", groupLabel), userFile: naming, unreadable: true, kept: true, planned: true},
		} {
			t.Run(group.name+"/"+tc.name, func(t *testing.T) {
				files := map[string]string{"named/BUILD.bazel": tc.build, "named/" + group.member: "{}", "user/BUILD.bazel": tc.userBuild, "user/" + group.user: tc.userFile}
				regular := []string{"BUILD.bazel", group.member}
				if tc.ownFile != "" {
					files["named/"+group.user] = tc.ownFile
					regular = append(regular, group.user)
				}
				kept := tc.kept
				if group.targets == nil {
					kept = tc.planned
				}
				args := fixture.Args(t, "named", files, regular)
				if tc.unreadable {
					fixture.MakeUnreadable(t, filepath.Join(args.Config.RepoRoot, "user", group.user))
				}
				file, err := rule.LoadData(filepath.Join(args.Dir, "BUILD.bazel"), args.Rel, []byte(tc.build))
				if err != nil {
					t.Fatal(err)
				}
				args.File = file
				lang := NewLanguage()
				result := fixture.GenerateAndFinish(lang, args)
				fixture.WantRefusals(t, lang, nil)
				srcs := func(rules []*rule.Rule) (srcs []string, found bool) {
					for _, r := range rules {
						if r.Name() == group.name {
							return r.AttrStrings(filesAttr(group.fileGroup.kind)), true
						}
					}
					return nil, false
				}
				if _, deleted := srcs(result.Empty); deleted == kept {
					t.Errorf("the group is deleted = %v, want %v", deleted, !kept)
				}
				if got, found := srcs(result.Gen); found != kept || found && !slices.Equal(got, []string{group.member}) {
					t.Errorf("srcs = %v, want the group %v with %s", got, kept, group.member)
				}
			})
		}
		t.Run(group.name+"/entries of a file that cannot be read", func(t *testing.T) {
			build := library(group.target, groupLabel)
			args := fixture.Args(t, "user", map[string]string{"named/BUILD.bazel": written, "named/" + group.member: "{}", "user/BUILD.bazel": build, "user/" + group.user: naming}, []string{"BUILD.bazel", group.user})
			fixture.MakeUnreadable(t, filepath.Join(args.Dir, group.user))
			got := common.ExistingRule(resolved(t, args, build, group.refusals...), group.kind, group.target)
			if got == nil || strings.Join(got.AttrStrings(group.attr), " ") != groupLabel {
				t.Errorf("the target no longer lists %s", groupLabel)
			}
		})
	}
}
