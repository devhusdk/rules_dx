package fixture

import (
	"context"
	"io/fs"
	"maps"
	"os"
	"path"
	"path/filepath"
	"regexp"
	"slices"
	"strings"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/treetest"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/merger"
	"github.com/bazelbuild/bazel-gazelle/repo"
	"github.com/bazelbuild/bazel-gazelle/resolve"
	bzl "github.com/bazelbuild/buildtools/build"
)

func Write(t testing.TB, root, name, content string) {
	t.Helper()
	file := filepath.Join(root, filepath.FromSlash(name))
	if err := os.MkdirAll(filepath.Dir(file), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(file, []byte(content), 0o644); err != nil {
		t.Fatal(err)
	}
}

var labelPackage = regexp.MustCompile(`"//([^":]+)`)

func makeNamedFolders(t testing.TB, root, build string) {
	t.Helper()
	for _, match := range labelPackage.FindAllStringSubmatch(build, -1) {
		if err := os.MkdirAll(filepath.Join(root, filepath.FromSlash(match[1])), 0o755); err != nil {
			t.Fatal(err)
		}
	}
}

func WriteAll(t testing.TB, root string, files map[string]string) {
	t.Helper()
	for name, content := range files {
		Write(t, root, name, content)
	}
}

func Args(t testing.TB, rel string, files map[string]string, regular []string) language.GenerateArgs {
	t.Helper()
	root := t.TempDir()
	WriteAll(t, root, files)
	return language.GenerateArgs{
		Config:       &config.Config{RepoRoot: root, ValidBuildFileNames: config.DefaultValidBuildFileNames},
		Dir:          filepath.Join(root, filepath.FromSlash(rel)),
		Rel:          rel,
		RegularFiles: regular,
	}
}

func GenerateAt(t testing.TB, lang language.Language, rel string, files map[string]string, regular []string) language.GenerateResult {
	t.Helper()
	args := Args(t, rel, files, regular)
	result := lang.GenerateRules(args)
	CheckUnedited(t, lang, args, result.Gen)
	return result
}

var ambiguousAttrs = []string{"alwayslink"}

func CheckUnedited(t testing.TB, lang language.Language, args language.GenerateArgs, gen []*rule.Rule) {
	t.Helper()
	entries := common.NewEntries(args, lang.Kinds())
	for _, r := range gen {
		if args.File != nil && slices.ContainsFunc(args.File.Rules, func(old *rule.Rule) bool { return old.Name() == r.Name() }) {
			continue
		}
		for _, attr := range entries.EditedAttrs(r) {
			if slices.Contains(ambiguousAttrs, attr) {
				continue
			}
			t.Errorf("%s(%s) is generated with %s = %s, which counts as an edit", r.Kind(), r.Name(), attr, bzl.FormatString(r.Attr(attr)))
		}
	}
}

func Created(t testing.TB, lang language.Language, file *rule.File, result language.GenerateResult) []*rule.Rule {
	t.Helper()
	text := func(r *rule.Rule) string {
		var out strings.Builder
		for _, attr := range r.AttrKeys() {
			out.WriteString(attr + " = " + bzl.FormatString(r.Attr(attr)) + "\n")
		}
		return out.String()
	}
	written := make(map[string]string)
	for _, r := range file.Rules {
		written[r.Name()] = text(r)
	}
	created := slices.DeleteFunc(slices.Clone(result.Gen), func(r *rule.Rule) bool {
		_, old := written[r.Name()]
		return old
	})
	for _, r := range result.Empty {
		delete(written, r.Name())
	}
	merger.MergeFile(file, result.Empty, result.Gen, merger.PreResolve, lang.Kinds(), nil)
	merged := make(map[string]string)
	for _, r := range file.Rules {
		merged[r.Name()] = text(r)
	}
	for name, want := range written {
		if merged[name] != want {
			t.Errorf("%s became\n%s\nwant\n%s", name, merged[name], want)
		}
	}
	return created
}

func Merge(t testing.TB, newLanguage func() language.Language, args language.GenerateArgs, build string) *rule.File {
	t.Helper()
	run := func(build string) *rule.File {
		file, err := rule.LoadData(filepath.Join(args.Dir, "BUILD.bazel"), args.Rel, []byte(build))
		if err != nil {
			t.Fatal(err)
		}
		args.File = file
		lang := newLanguage()
		result := GenerateAndFinish(lang, args)
		if got := Refusals(t, lang); len(got) != 0 {
			t.Fatalf("refusals = %#v, want none", got)
		}
		CheckUnedited(t, lang, args, result.Gen)
		after := args
		after.OtherGen, after.OtherEmpty = slices.Concat(args.OtherGen, result.Gen), slices.Concat(args.OtherEmpty, result.Empty)
		common.NoticeMissingMains(after)
		common.NoticeExcludedOnly(after)
		common.NoticeUncheckedFiles(after)
		noticeLostDeps := common.DeletedPrograms(after)
		merger.MergeFile(file, result.Empty, result.Gen, merger.PreResolve, lang.Kinds(), nil)
		noticeLostDeps()
		return file
	}
	merged := run(build)
	once := string(merged.Format())
	for _, count := range []string{"second", "third"} {
		if again := string(run(once).Format()); again != once {
			t.Errorf("a %s run changed\n%s\nto\n%s", count, once, again)
			break
		}
	}
	return merged
}

type mappedLang struct {
	language.Language
	c *config.Config
}

func (l mappedLang) mapKinds(rules []*rule.Rule) {
	for _, r := range rules {
		if mapped, ok := l.c.KindMap[r.Kind()]; ok {
			r.SetKind(mapped.KindName)
		}
	}
}

func (l mappedLang) unmapped(r *rule.Rule) *rule.Rule {
	same := *r
	for kind, mapped := range l.c.KindMap {
		if mapped.KindName == r.Kind() {
			same.SetKind(kind)
		}
	}
	return &same
}

func (l mappedLang) Kinds() map[string]rule.KindInfo {
	kinds := maps.Clone(l.Language.Kinds())
	for kind, mapped := range l.c.KindMap {
		kinds[mapped.KindName] = kinds[kind]
	}
	return kinds
}

func (l mappedLang) Imports(c *config.Config, r *rule.Rule, f *rule.File) []resolve.ImportSpec {
	return l.Language.Imports(c, l.unmapped(r), f)
}

func (l mappedLang) Resolve(c *config.Config, ix *resolve.RuleIndex, rc *repo.RemoteCache, r *rule.Rule, imports any, from label.Label) {
	l.Language.Resolve(c, ix, rc, l.unmapped(r), imports, from)
}

func resolveMerged(t testing.TB, newLanguage func() language.Language, root, rel, build string, regular, subdirs []string) (merged string, refusals []string) {
	t.Helper()
	dir := filepath.Join(root, filepath.FromSlash(rel))
	file, err := rule.LoadData(filepath.Join(dir, "BUILD.bazel"), rel, []byte(build))
	if err != nil {
		t.Fatal(err)
	}
	cfg := ResolverConfig(t, file.Directives)
	cfg.RepoRoot, cfg.ValidBuildFileNames = root, config.DefaultValidBuildFileNames
	(&config.CommonConfigurer{}).Configure(cfg, rel, file)
	lang := newLanguage()
	mapped := mappedLang{lang, cfg}
	if before, ok := lang.(interface{ Before(context.Context) }); ok {
		before.Before(context.Background())
	}
	lang.Configure(cfg, rel, file)
	args := language.GenerateArgs{Config: cfg, Dir: dir, Rel: rel, File: file, RegularFiles: regular, Subdirs: subdirs}
	result := lang.GenerateRules(args)
	CheckUnedited(t, lang, args, result.Gen)
	for _, rules := range [][]*rule.Rule{file.Rules, result.Gen, result.Empty} {
		mapped.mapKinds(rules)
	}
	merger.MergeFile(file, result.Empty, result.Gen, merger.PreResolve, mapped.Kinds(), nil)
	index := resolve.NewRuleIndex(func(*rule.Rule, string) resolve.Resolver { return mapped })
	for _, r := range file.Rules {
		index.AddRule(cfg, r, file)
	}
	index.Finish()
	for i, r := range result.Gen {
		mapped.Resolve(cfg, index, nil, r, result.Imports[i], label.New("", rel, r.Name()))
	}
	refusals = Refusals(t, lang)
	merger.MergeFile(file, result.Empty, result.Gen, merger.PostResolve, mapped.Kinds(), nil)
	return string(file.Format()), refusals
}

func MergeDeps(t testing.TB, newLanguage func() language.Language, files map[string]string, build string) string {
	t.Helper()
	return MergeDepsAt(t, newLanguage, "app", files, build)
}

func MergeDepsAt(t testing.TB, newLanguage func() language.Language, rel string, files map[string]string, build string) string {
	t.Helper()
	root := t.TempDir()
	WriteAll(t, filepath.Join(root, rel), files)
	makeNamedFolders(t, root, build)
	var regular, subdirs []string
	for _, name := range slices.Sorted(maps.Keys(files)) {
		if dir, _, nested := strings.Cut(name, "/"); nested {
			subdirs = append(subdirs, dir)
		} else {
			regular = append(regular, name)
		}
	}
	run := func(build string) string {
		merged, refusals := resolveMerged(t, newLanguage, root, rel, build, regular, slices.Compact(subdirs))
		if len(refusals) != 0 {
			t.Fatalf("refusals = %#v, want none", refusals)
		}
		return merged
	}
	once := run(build)
	if again := run(once); again != once {
		t.Errorf("a second run changed\n%s\nto\n%s", once, again)
	}
	return once
}

func CheckMergedDeps(t *testing.T, newLanguage func() language.Language, files map[string]string, build, want string) string {
	t.Helper()
	return CheckMergedDepsAt(t, newLanguage, "app", files, build, want)
}

func CheckMergedDepsAt(t *testing.T, newLanguage func() language.Language, rel string, files map[string]string, build, want string) string {
	t.Helper()
	merged := MergeDepsAt(t, newLanguage, rel, files, build)
	deps := func(text string) string {
		file, err := rule.LoadData("BUILD.bazel", "app", []byte(text))
		if err != nil {
			t.Fatal(err)
		}
		for _, r := range file.Rules {
			if expr := r.Attr("deps"); expr != nil {
				return bzl.FormatString(expr)
			}
		}
		return ""
	}
	formatted, err := bzl.ParseBuild("BUILD.bazel", []byte("x(deps = "+want+")\n"))
	if err != nil {
		t.Fatal(err)
	}
	if got, wantDeps := deps(merged), deps(string(bzl.Format(formatted))); got != wantDeps {
		t.Errorf("deps = %s, want %s", got, wantDeps)
	}
	return merged
}

type Step struct {
	Write        map[string]string
	Remove       []string
	Replace, New string
	Want         map[string]string
	Broken       []string
	Lost         []string
	Notices      []string
	Skipped      []string
	Refused      []string
	Resolved     string
	Unchecked    []common.UncheckedFile
}

func Rerun(t *testing.T, newLanguage func() language.Language, build string, steps ...Step) *rule.File {
	t.Helper()
	return RerunAt(t, newLanguage, "pkg/demo", build, steps...)
}

func RerunAt(t *testing.T, newLanguage func() language.Language, rel, build string, steps ...Step) *rule.File {
	t.Helper()
	root := t.TempDir()
	dir := filepath.Join(root, filepath.FromSlash(rel))
	format := func(expr bzl.Expr) string {
		return strings.NewReplacer(",\n]", "]", ",\n}", "}", "\n", "", " ", "").Replace(bzl.FormatString(expr))
	}
	var merged *rule.File
	var written string
	files := map[string]string{}
	for i, step := range steps {
		maps.Copy(files, step.Write)
		for _, name := range step.Remove {
			if _, exists := files[name]; !exists {
				t.Fatalf("step %d: no step wrote %s, so it cannot be removed", i, name)
			}
			delete(files, name)
		}
		if len(step.Remove) == 0 {
			WriteAll(t, dir, step.Write)
		} else {
			root = t.TempDir()
			dir = filepath.Join(root, filepath.FromSlash(rel))
			WriteAll(t, dir, files)
		}
		if !strings.Contains(build, step.Replace) {
			t.Fatalf("step %d: %q is not in\n%s", i, step.Replace, build)
		}
		build = strings.Replace(build, step.Replace, step.New, 1)
		makeNamedFolders(t, root, build)
		if i == 0 || len(step.Remove) > 0 || build != written {
			Write(t, dir, "BUILD.bazel", build)
			written = build
		}
		args := language.GenerateArgs{
			Config: &config.Config{RepoRoot: root, RepoName: "demo_repo", ValidBuildFileNames: config.DefaultValidBuildFileNames, Exts: map[string]any{}},
			Dir:    dir,
			Rel:    rel,
		}
		entries, err := os.ReadDir(dir)
		if err != nil {
			t.Fatal(err)
		}
		for _, entry := range entries {
			if entry.IsDir() {
				args.Subdirs = append(args.Subdirs, entry.Name())
			} else {
				args.RegularFiles = append(args.RegularFiles, entry.Name())
			}
		}
		common.TakeMissingMains()
		common.TakeLostDeps()
		common.TakeUncheckedFiles()
		before := build
		common.TakeSkippedFiles()
		merged = Merge(t, newLanguage, args, build)
		for _, check := range []struct {
			name    string
			notices []common.BuildNotice
			want    []string
		}{{"broken targets", common.TakeMissingMains(), step.Broken}, {"lost deps", common.TakeLostDeps(), step.Lost}, {"skipped files", common.TakeSkippedFiles(), step.Skipped}} {
			var got []string
			for _, notice := range check.notices {
				got = append(got, notice.Message)
			}
			if !slices.Equal(got, check.want) {
				t.Errorf("step %d: %s = %q, want %q", i, check.name, got, check.want)
			}
		}
		if unchecked := common.TakeUncheckedFiles(); !slices.Equal(unchecked, step.Unchecked) {
			t.Errorf("step %d: unchecked files = %q, want %q", i, unchecked, step.Unchecked)
		}
		build = string(merged.Format())
		common.TakeDepNotices()
		resolved, refusals := resolveMerged(t, newLanguage, root, rel, before, args.RegularFiles, args.Subdirs)
		if !slices.Equal(refusals, step.Refused) {
			t.Errorf("step %d: refusals = %q, want %q", i, refusals, step.Refused)
		}
		var notices []string
		for _, notice := range common.TakeDepNotices() {
			notices = append(notices, notice.Message)
		}
		if !slices.Equal(notices, step.Notices) {
			t.Errorf("step %d: dep notices = %q, want %q", i, notices, step.Notices)
		}
		if len(refusals) == 0 {
			if again, _ := resolveMerged(t, newLanguage, root, rel, resolved, args.RegularFiles, args.Subdirs); again != resolved {
				t.Errorf("step %d: a second run changed\n%s\nto\n%s", i, resolved, again)
			}
			common.TakeDepNotices()
		}
		if step.Resolved != "" && resolved != step.Resolved {
			t.Errorf("step %d: resolved\n%s\nwant\n%s", i, resolved, step.Resolved)
		}
		got := map[string]string{}
		for _, r := range merged.Rules {
			got[r.Name()] = r.Kind()
			for _, key := range r.AttrKeys() {
				got[r.Name()+"."+key] = format(r.Attr(key))
			}
		}
		for key, want := range step.Want {
			if got[key] != want {
				t.Errorf("step %d: %s = %s, want %s in\n%s", i, key, got[key], want, build)
			}
		}
	}
	return merged
}

func Generate(t testing.TB, lang language.Language, files map[string]string, regular []string) language.GenerateResult {
	t.Helper()
	return GenerateAt(t, lang, "pkg/demo", files, regular)
}

func GenerateRoot(t testing.TB, lang language.Language, repoName string, files map[string]string) language.GenerateResult {
	t.Helper()
	root := t.TempDir()
	regular := treetest.Write(t, root, files)
	args := language.GenerateArgs{
		Config:       &config.Config{RepoRoot: root, RepoName: repoName},
		Dir:          root,
		Rel:          "",
		RegularFiles: regular,
	}
	result := lang.GenerateRules(args)
	CheckUnedited(t, lang, args, result.Gen)
	return result
}

func CheckRootLibrary(t *testing.T, lang language.Language, kind string, files map[string]string, srcs string) {
	t.Helper()
	for _, tc := range []struct{ repoName, want string }{{"demo-repo", "demo_repo"}, {"", "lib"}} {
		result := GenerateRoot(t, lang, tc.repoName, files)
		if len(result.Gen) != 1 || result.Gen[0].Kind() != kind || result.Gen[0].Name() != tc.want {
			t.Fatalf("repo %q: generated %+v, want one %s(%s)", tc.repoName, result.Gen, kind, tc.want)
		}
		if got := strings.Join(result.Gen[0].AttrStrings("srcs"), ","); got != srcs {
			t.Errorf("repo %q: srcs = %q, want %s", tc.repoName, got, srcs)
		}
	}
}

func Refusals(t testing.TB, lang language.Language) []string {
	t.Helper()
	lm, ok := lang.(language.LifecycleManager)
	if !ok {
		t.Fatalf("%T does not implement language.LifecycleManager", lang)
	}
	lm.AfterResolvingDeps(context.Background())
	return common.Messages(common.Errors.Take())
}

func GenerateAndFinish(lang language.Language, args language.GenerateArgs) language.GenerateResult {
	result := lang.GenerateRules(args)
	finisher, ok := lang.(common.PackageFinisher)
	if !ok {
		return result
	}
	args.OtherGen = slices.Concat(args.OtherGen, result.Gen)
	args.OtherEmpty = slices.Concat(args.OtherEmpty, result.Empty)
	finished, errs := finisher.FinishPackage(args)
	common.Errors.Add(errs...)
	return language.GenerateResult{
		Gen:     slices.Concat(result.Gen, finished.Gen),
		Imports: slices.Concat(result.Imports, finished.Imports),
		Empty:   slices.Concat(result.Empty, finished.Empty),
	}
}

func CheckPackageRefusals(t testing.TB, lang language.Language, files map[string]string, nestedSources bool, want []string) {
	t.Helper()
	args := Args(t, "pkg/demo", nil, nil)
	build := files["BUILD.bazel"]
	for name, content := range files {
		Write(t, args.Dir, name, content)
		if name != "BUILD.bazel" && (!strings.Contains(name, "/") || nestedSources && build == "") {
			args.RegularFiles = append(args.RegularFiles, name)
		}
	}
	if build != "" {
		file, err := rule.LoadData("BUILD.bazel", args.Rel, []byte(build))
		if err != nil {
			t.Fatal(err)
		}
		args.File = file
	}
	lang.GenerateRules(args)
	WantRefusals(t, lang, want)
}

func WantRefusals(t testing.TB, lang language.Language, want []string) {
	t.Helper()
	WantMessages(t, Refusals(t, lang), want)
}

func WantMessages(t testing.TB, got, want []string) {
	t.Helper()
	if len(got) != len(want) {
		t.Fatalf("messages = %q, want %q", got, want)
	}
	for i := range want {
		WantRefusal(t, got[i], want[i])
	}
}

func Refusal(t testing.TB, lang language.Language) string {
	t.Helper()
	got := Refusals(t, lang)
	if len(got) != 1 {
		t.Fatalf("refusals = %q, want exactly one", got)
	}
	return got[0]
}

func Refuse(t testing.TB, lang language.Language, files map[string]string, regular []string) string {
	t.Helper()
	result := Generate(t, lang, files, regular)
	if len(result.Gen) != 0 {
		t.Fatalf("generated %d rules, want 0 with a recorded failure", len(result.Gen))
	}
	return Refusal(t, lang)
}

func ReplaceWithDirectory(t testing.TB, name string) {
	t.Helper()
	if err := os.Remove(name); err != nil {
		t.Fatal(err)
	}
	if err := os.Mkdir(name, 0o755); err != nil {
		t.Fatal(err)
	}
}

func CheckReads(t *testing.T, newLang func() language.Language, file string, setup func(t *testing.T) language.GenerateArgs) {
	t.Helper()
	for _, tc := range []struct {
		name   string
		change func(t testing.TB, name string)
		want   []string
	}{
		{"readable", func(testing.TB, string) {}, nil},
		{"missing", func(t testing.TB, name string) {
			if err := os.Remove(name); err != nil {
				t.Fatal(err)
			}
		}, nil},
		{"unreadable", ReplaceWithDirectory, []string{": read " + path.Base(file) + ": "}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			args := setup(t)
			if args.Config.Exts == nil {
				args.Config.Exts = map[string]any{}
			}
			common.CacheDirs(args.Config)
			if !common.IsFile(args.Config, file) {
				t.Fatalf("%s is not a file", file)
			}
			tc.change(t, filepath.Join(args.Config.RepoRoot, filepath.FromSlash(file)))
			lang := newLang()
			GenerateAndFinish(lang, args)
			WantRefusals(t, lang, tc.want)
		})
	}
}

func ParsedPackage(parsed common.ParsedSource) (string, error) {
	return parsed.Package, parsed.PackageErr
}

func WantRefusal(t testing.TB, got, want string) {
	t.Helper()
	if !strings.Contains(got, want) {
		t.Fatalf("refusal = %q, want it to contain %q", got, want)
	}
}

func ResolverConfig(t testing.TB, directives []rule.Directive) *config.Config {
	t.Helper()
	cfg := config.New()
	resolver := &resolve.Configurer{}
	resolver.RegisterFlags(nil, "update", cfg)
	if err := resolver.CheckFlags(nil, cfg); err != nil {
		t.Fatal(err)
	}
	resolver.Configure(cfg, "app", &rule.File{Directives: directives})
	return cfg
}

func RulesDxNames() map[string]func(string) string {
	return map[string]func(string) string{
		"rules_dx": nil,
		"dx": func(module string) string {
			if module == "rules_dx" {
				return "dx"
			}
			return ""
		},
	}
}

func DirectivesFile(t testing.TB, directives string) *rule.File {
	t.Helper()
	f, err := rule.LoadData("BUILD.bazel", "", []byte(directives))
	if err != nil {
		t.Fatal(err)
	}
	return f
}

func ResolveImports(t testing.TB, lang *common.SingleLang, kind, directives string, srcs map[string]string, imports ...string) *rule.Rule {
	t.Helper()
	return ResolveSet(t, lang, kind, "consumer", directives, srcs, common.ImportSet{Names: imports})
}

func ResolveSet(t testing.TB, lang *common.SingleLang, kind, consumer, directives string, srcs map[string]string, imports common.ImportSet) *rule.Rule {
	t.Helper()
	root := t.TempDir()
	lang.Before(context.Background())
	f := DirectivesFile(t, directives)
	cfg := ResolverConfig(t, f.Directives)
	lang.Configure(cfg, consumer, f)
	lang.GenerateRules(language.GenerateArgs{Config: cfg, Dir: filepath.Join(root, filepath.FromSlash(consumer)), Rel: consumer})
	r := rule.NewRule(kind, path.Base(consumer))
	lang.Resolve(cfg, indexOf(t, lang, cfg, root, kind, srcs), nil, r, imports, label.New("", consumer, path.Base(consumer)))
	return r
}

func ResolveWritten(t testing.TB, lang *common.SingleLang, kind, consumer, build string, sources, srcs map[string]string) *rule.Rule {
	t.Helper()
	root := t.TempDir()
	dir := filepath.Join(root, filepath.FromSlash(consumer))
	WriteAll(t, dir, sources)
	f, err := rule.LoadData(filepath.Join(dir, "BUILD.bazel"), consumer, []byte(build))
	if err != nil {
		t.Fatal(err)
	}
	lang.Before(context.Background())
	cfg := ResolverConfig(t, nil)
	cfg.RepoRoot = root
	lang.Configure(cfg, consumer, f)
	result := lang.GenerateRules(language.GenerateArgs{Config: cfg, Dir: dir, Rel: consumer, File: f, RegularFiles: slices.Sorted(maps.Keys(sources))})
	index := indexOf(t, lang, cfg, root, kind, srcs)
	for i, r := range result.Gen {
		if r.Kind() == kind {
			lang.Resolve(cfg, index, nil, r, result.Imports[i], label.New("", consumer, r.Name()))
			return r
		}
	}
	t.Fatalf("no %s was generated", kind)
	return nil
}

func indexOf(t testing.TB, lang *common.SingleLang, cfg *config.Config, root, kind string, srcs map[string]string) *resolve.RuleIndex {
	t.Helper()
	index := resolve.NewRuleIndex(func(*rule.Rule, string) resolve.Resolver { return lang })
	for file, content := range srcs {
		Write(t, root, file, content)
		pkg, src := path.Dir(file), path.Base(file)
		r := rule.NewRule(kind, path.Base(pkg))
		r.SetAttr("srcs", []string{src})
		index.AddRule(cfg, r, rule.EmptyFile(filepath.Join(root, pkg, "BUILD.bazel"), pkg))
	}
	index.Finish()
	return index
}

func CheckMavenInstall(t *testing.T, newLanguage func() language.Language, kind string) {
	t.Helper()
	for _, tc := range []struct{ name, file, directives, want string }{
		{"root lock", "maven_install.json", "", "@maven//:com_google_guava_guava"},
		{"directive", "third_party/jvm/lock.json", "# gazelle:dx_external maven third_party/jvm/lock.json hub\n", "@hub//:com_google_guava_guava"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			CheckLockedImports(t, newLanguage(), LockedImports{
				Kind:       kind,
				Lock:       tc.file,
				Content:    `{"packages": {"com.google.guava:guava": ["com.google.common.collect"]}}`,
				Directives: tc.directives,
				Imports:    common.WrapImportSet([]string{"com.google.common.collect.ImmutableList"}),
				Deps:       tc.want,
			})
		})
	}
}

func CheckUnreadableSource(t *testing.T, newLanguage func() language.Language, kind, attr, src string) {
	t.Helper()
	for _, tc := range []struct {
		name  string
		files map[string]string
		want  []string
	}{
		{"missing", nil, nil},
		{"unreadable", map[string]string{"pkg/" + src + "/child": ""}, []string{"read " + src + ":"}},
	} {
		t.Run(attr+" "+tc.name, func(t *testing.T) {
			root := t.TempDir()
			WriteAll(t, root, tc.files)
			f := rule.EmptyFile(filepath.Join(root, "pkg", "BUILD.bazel"), "pkg")
			r := rule.NewRule(kind, "pkg")
			r.SetAttr(attr, []string{src})
			r.Insert(f)
			common.Errors.Reset()
			lang := newLanguage()
			lang.Imports(&config.Config{RepoRoot: root}, r, f)
			common.MustAs[language.LifecycleManager](lang).AfterResolvingDeps(context.Background())
			WantErrors(t, common.Messages(common.Errors.Take()), tc.want...)
		})
	}
}

func WantErrors(t testing.TB, got []string, want ...string) {
	t.Helper()
	if len(got) != len(want) {
		t.Fatalf("errors = %q, want one for each of %q", got, want)
	}
	for i, w := range want {
		if !strings.Contains(got[i], w) {
			t.Errorf("error %d = %q, want it to contain %q", i, got[i], w)
		}
	}
}

type LockedImports struct {
	Kind, Lock, Content, Directives string
	Imports                         any
	Deps                            string
	ApparentName                    func(module string) string
}

func CheckLockedImports(t *testing.T, lang language.Language, tc LockedImports) {
	t.Helper()
	f := DirectivesFile(t, tc.Directives)
	cfg := ResolverConfig(t, f.Directives)
	cfg.RepoRoot = t.TempDir()
	cfg.ModuleToApparentName = tc.ApparentName
	Write(t, cfg.RepoRoot, tc.Lock, tc.Content)
	common.MustAs[language.LifecycleManager](lang).Before(context.Background())
	lang.Configure(cfg, "", f)
	r := rule.NewRule(tc.Kind, "app")
	lang.Resolve(cfg, resolve.NewRuleIndex(func(*rule.Rule, string) resolve.Resolver { return nil }), nil, r, tc.Imports, label.New("", "app", "app"))
	if common.MustAs[common.Reporter](lang).Failed() {
		t.Fatal("a locked import was reported")
	}
	want := strings.Split(tc.Deps, ",")
	slices.Sort(want)
	if got := slices.Sorted(slices.Values(r.AttrStrings("deps"))); !slices.Equal(got, want) {
		t.Errorf("deps = %q, want %q", got, want)
	}
}

type failReadDirFS struct {
	fs.FS
	dir string
}

func FailReadDir(fsys fs.FS, dir string) fs.FS { return failReadDirFS{FS: fsys, dir: dir} }

func (f failReadDirFS) ReadDir(name string) ([]fs.DirEntry, error) {
	if name == f.dir {
		return nil, &fs.PathError{Op: "readdir", Path: name, Err: fs.ErrPermission}
	}
	return fs.ReadDir(f.FS, name)
}

func (f failReadDirFS) Stat(name string) (fs.FileInfo, error) { return fs.Stat(f.FS, name) }
