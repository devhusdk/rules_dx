package invariants

import (
	"bytes"
	"encoding/json"
	"errors"
	"fmt"
	"io/fs"
	"maps"
	"os"
	"os/exec"
	"path"
	"path/filepath"
	"slices"
	"strconv"
	"strings"
	"testing"
	"unicode/utf8"

	"github.com/bazelbuild/buildtools/build"
	"github.com/bazelbuild/rules_go/go/runfiles"
)

const (
	marker       = "//hand/written:marker"
	markerTag    = "hand-written"
	renameSuffix = "_renamed"
	listing      = "DX_GENERATE_LIST_UNRESOLVED=1"
)

var dependencyAttrs = []string{"deps", "runtime_deps", "exports"}

type refusal struct {
	Reason string
	Says   string
	Steps  map[string][]string
}

type staleReference struct {
	Issue  int
	Listed bool
	Steps  map[string][]string
}

type expectation struct {
	refused map[string]refusal
	stale   map[string]staleReference
}

type testCase struct {
	name  string
	files map[string]string
	args  []string
	fails bool
}

type workspace struct {
	gazelle string
	args    []string
}

type steps struct {
	name     string
	expected expectation
	lines    []string
	refusals map[string]bool
	stale    map[string]bool
}

func loadExpected(t *testing.T, language string, languages []string) map[string]expectation {
	file := filepath.Join(os.Getenv("TEST_SRCDIR"), os.Getenv("TEST_WORKSPACE"), "gazelle", "invariants", "expected_failures.json")
	content, err := os.ReadFile(file)
	if err != nil {
		t.Fatal(err)
	}
	var listed struct {
		Refusals []refusal
		Stale    []staleReference
	}
	decoder := json.NewDecoder(bytes.NewReader(content))
	decoder.DisallowUnknownFields()
	if err = decoder.Decode(&listed); err != nil {
		t.Fatal(err)
	}
	found := map[string]expectation{}
	of := func(name string) expectation {
		owner, _, _ := strings.Cut(name, "/")
		if !slices.Contains(languages, owner) {
			t.Errorf("expected_failures.json names the case %s of an unknown language", name)
		}
		if _, ok := found[name]; !ok {
			found[name] = expectation{refused: map[string]refusal{}, stale: map[string]staleReference{}}
		}
		return found[name]
	}
	for _, entry := range listed.Refusals {
		for name, steps := range entry.Steps {
			for _, step := range steps {
				of(name).refused[step] = entry
			}
		}
	}
	for _, entry := range listed.Stale {
		for name, steps := range entry.Steps {
			for _, step := range steps {
				of(name).stale[step] = entry
			}
		}
	}
	maps.DeleteFunc(found, func(name string, _ expectation) bool { return !strings.HasPrefix(name, language+"/") })
	return found
}

func (s *steps) ran(step string) {
	s.lines = append(s.lines, "ran     "+step)
}

func (s *steps) skipped(step, why string) {
	s.lines = append(s.lines, "skipped "+step+": "+why)
}

func (s *steps) refused(t *testing.T, step, output string, err error) {
	entry, listed := s.expected.refused[step]
	s.refusals[step] = true
	if !listed || !strings.Contains(output, entry.Says) {
		t.Errorf("[%s] %s: gazelle failed: %v\n%s", s.name, step, err, output)
		s.skipped(step, "gazelle failed unexpectedly")
		return
	}
	s.skipped(step, "gazelle refuses: "+entry.Reason)
}

func (s *steps) checked(t *testing.T, step string, listed bool, problems []string) {
	entry, known := s.expected.stale[step]
	if known && entry.Listed != listed {
		t.Errorf("[%s] %s needs %s: %t, listed with #%d as %t", s.name, step, listing, listed, entry.Issue, entry.Listed)
	}
	switch {
	case !known:
		for _, problem := range problems {
			t.Errorf("[%s] %s: %s", s.name, step, problem)
		}
	case len(problems) > 0:
		s.stale[step] = true
		s.lines = append(s.lines, fmt.Sprintf("known   %s: #%d: %s", step, entry.Issue, strings.Join(problems, "; ")))
	}
}

func (s *steps) finish(t *testing.T) {
	for _, step := range slices.Sorted(maps.Keys(s.expected.refused)) {
		if !s.refusals[step] {
			t.Errorf("[%s] %s is listed as refused but was not", s.name, step)
		}
	}
	for _, step := range slices.Sorted(maps.Keys(s.expected.stale)) {
		if !s.stale[step] {
			t.Errorf("[%s] %s is listed with #%d but leaves no stale reference", s.name, step, s.expected.stale[step].Issue)
		}
	}
	t.Logf("%s\n%s", s.name, strings.Join(s.lines, "\n"))
}

type target struct {
	pkg, name string
}

func loadCases(t *testing.T, language string) []testCase {
	testdata := filepath.Join(os.Getenv("TEST_SRCDIR"), os.Getenv("TEST_WORKSPACE"), "gazelle", language, "testdata")
	entries, err := os.ReadDir(testdata)
	if err != nil {
		t.Fatal(err)
	}
	var cases []testCase
	for _, entry := range entries {
		if !entry.IsDir() {
			continue
		}
		c := readCase(t, filepath.Join(testdata, entry.Name()))
		if c.files == nil {
			continue
		}
		c.name = language + "/" + entry.Name()
		cases = append(cases, c)
	}
	if len(cases) == 0 {
		t.Fatal("no cases found")
	}
	return cases
}

func readCase(t *testing.T, dir string) testCase {
	c := testCase{files: map[string]string{}}
	isCase := false
	walkErr := filepath.WalkDir(dir, func(file string, entry fs.DirEntry, err error) error {
		if err != nil || entry.IsDir() {
			return err
		}
		rel, err := filepath.Rel(dir, file)
		if err != nil {
			return err
		}
		rel = filepath.ToSlash(rel)
		if strings.HasSuffix(rel, ".out") {
			return nil
		}
		content, err := os.ReadFile(file)
		if err != nil {
			return err
		}
		switch rel {
		case "arguments.txt":
			c.args = strings.Fields(string(content))
			return nil
		case "expectedExitCode.txt":
			code, parseErr := strconv.Atoi(strings.TrimSpace(string(content)))
			c.fails = code != 0
			return parseErr
		case "expectedStdout.txt", "expectedStderr.txt":
			return nil
		case "WORKSPACE", "MODULE.bazel":
			isCase = true
		}
		if stem, ok := strings.CutSuffix(rel, ".in"); ok && path.Base(stem) == "BUILD" {
			rel = stem + ".bazel"
		}
		c.files[rel] = string(content)
		return nil
	})
	if walkErr != nil {
		t.Fatal(walkErr)
	}
	if !isCase {
		c.files = nil
	}
	return c
}

func isBuildFile(file string) bool {
	base := filepath.Base(file)
	return base == "BUILD" || base == "BUILD.bazel"
}

func (w workspace) run(t *testing.T, files map[string]string, env ...string) (map[string]string, string, error) {
	dir := t.TempDir()
	for file, content := range files {
		full := filepath.Join(dir, filepath.FromSlash(file))
		if err := os.MkdirAll(filepath.Dir(full), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(full, []byte(content), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	cmd := exec.CommandContext(t.Context(), w.gazelle, w.args...)
	var output bytes.Buffer
	cmd.Stdout, cmd.Stderr = &output, &output
	cmd.Dir = dir
	cmd.Env = append(append(os.Environ(), "BUILD_WORKSPACE_DIRECTORY="+dir), env...)
	runErr := cmd.Run()
	var exit *exec.ExitError
	if runErr != nil && !errors.As(runErr, &exit) {
		t.Fatal(runErr)
	}
	after := map[string]string{}
	err := filepath.WalkDir(dir, func(file string, entry fs.DirEntry, err error) error {
		if err != nil || entry.IsDir() || !isBuildFile(file) {
			return err
		}
		rel, err := filepath.Rel(dir, file)
		if err != nil {
			return err
		}
		content, err := os.ReadFile(file)
		after[filepath.ToSlash(rel)] = string(content)
		return err
	})
	if err != nil {
		t.Fatal(err)
	}
	return after, output.String(), runErr
}

func parse(t *testing.T, file, content string) *build.File {
	parsed, err := build.ParseBuild(file, []byte(content))
	if err != nil {
		t.Fatalf("parse %s: %v", file, err)
	}
	return parsed
}

func rules(t *testing.T, builds map[string]string) map[target]*build.Rule {
	found := map[target]*build.Rule{}
	for file, content := range builds {
		pkg := strings.TrimPrefix(path.Dir(file), ".")
		for _, rule := range parse(t, file, content).Rules("") {
			if name := rule.AttrString("name"); name != "" {
				found[target{pkg, name}] = rule
			}
		}
	}
	return found
}

func literals(expr build.Expr) []string {
	var found []string
	if expr == nil {
		return found
	}
	build.Walk(expr, func(node build.Expr, _ []build.Expr) {
		if text, ok := node.(*build.StringExpr); ok {
			found = append(found, text.Value)
		}
	})
	return found
}

func merged(files, builds map[string]string) map[string]string {
	all := maps.Clone(files)
	maps.Copy(all, builds)
	return all
}

func keepComment(value string) *build.StringExpr {
	text := &build.StringExpr{Value: value}
	text.Comment().Suffix = []build.Comment{{Token: "# keep"}}
	return text
}

func addByHand(t *testing.T, builds map[string]string) (map[string]string, map[target][]string) {
	edited := map[string]string{}
	added := map[target][]string{}
	for file, content := range builds {
		pkg := strings.TrimPrefix(path.Dir(file), ".")
		parsed := parse(t, file, content)
		for _, rule := range parsed.Rules("") {
			name := rule.AttrString("name")
			if name == "" {
				continue
			}
			at := target{pkg, name}
			if rule.Attr("tags") == nil {
				rule.SetAttr("tags", &build.ListExpr{List: []build.Expr{&build.StringExpr{Value: markerTag}}})
				added[at] = append(added[at], markerTag)
			}
			if list, ok := rule.Attr("deps").(*build.ListExpr); ok {
				list.List = append(list.List, keepComment(marker))
				list.ForceMultiLine = true
				added[at] = append(added[at], marker)
			}
		}
		edited[file] = string(build.Format(parsed))
	}
	return edited, added
}

func sortedTargets(found map[target]*build.Rule) []target {
	return slices.SortedFunc(maps.Keys(found), func(a, b target) int {
		return strings.Compare(a.pkg+":"+a.name, b.pkg+":"+b.name)
	})
}

func references(pkg, value, file string) bool {
	if label, ok := strings.CutPrefix(value, "//"); ok {
		of, name, found := strings.Cut(label, ":")
		return found && path.Join(of, name) == file
	}
	name := strings.TrimPrefix(value, ":")
	return name != "" && !strings.HasPrefix(name, "@") && path.Join(pkg, name) == file
}

func localTarget(pkg, value string) (target, bool) {
	if label, ok := strings.CutPrefix(value, "//"); ok {
		of, name, found := strings.Cut(label, ":")
		if !found {
			name = path.Base(of)
		}
		return target{of, name}, true
	}
	if name, ok := strings.CutPrefix(value, ":"); ok {
		return target{pkg, name}, true
	}
	return target{}, false
}

func without(files map[string]string, file string) map[string]string {
	left := maps.Clone(files)
	delete(left, file)
	return left
}

func reported(output string, at target) bool {
	return strings.Contains(output, `"`+at.name+`" in `+path.Join(at.pkg, "BUILD"))
}

func unchanged(t *testing.T, step string, before, after map[string]string) {
	for _, file := range slices.Sorted(maps.Keys(merged(before, after))) {
		if isBuildFile(file) && before[file] != after[file] {
			t.Errorf("%s: gazelle failed and still changed %s from\n%s\nto\n%s", step, file, before[file], after[file])
		}
	}
}

func staleReferences(file, output string, written, before, after map[target]*build.Rule) []string {
	var problems []string
	for _, at := range sortedTargets(after) {
		rule := after[at]
		if _, byHand := written[at]; byHand || reported(output, at) {
			continue
		}
		for _, key := range rule.AttrKeys() {
			for _, value := range literals(rule.Attr(key)) {
				if key != "name" && references(at.pkg, value, file) {
					problems = append(problems, fmt.Sprintf("//%s:%s still names it in %s", at.pkg, at.name, key))
				}
				dep, local := localTarget(at.pkg, value)
				if !local || !slices.Contains(dependencyAttrs, key) {
					continue
				}
				if _, existed := before[dep]; existed && after[dep] == nil {
					problems = append(problems, fmt.Sprintf("//%s:%s still depends on the removed %s", at.pkg, at.name, value))
				}
			}
		}
	}
	return problems
}

func checkCase(t *testing.T, gazelle string, c testCase, expected expectation) {
	done := &steps{name: c.name, expected: expected, refusals: map[string]bool{}, stale: map[string]bool{}}
	defer done.finish(t)
	w := workspace{gazelle: gazelle, args: c.args}
	builds, output, err := w.run(t, c.files)
	if err != nil {
		if c.fails {
			done.skipped("every step", "the case declares a non-zero exit code")
			return
		}
		t.Fatalf("first run: %v\n%s", err, output)
	}
	done.ran("first run")
	settled := merged(c.files, builds)
	written := map[string]string{}
	for file, content := range c.files {
		if isBuildFile(file) {
			written[file] = content
		}
	}
	byHand := rules(t, written)
	generated := rules(t, builds)

	again, output, err := w.run(t, settled)
	if err != nil {
		t.Fatalf("second run: %v\n%s", err, output)
	}
	done.ran("second run")
	for _, file := range slices.Sorted(maps.Keys(merged(builds, again))) {
		if builds[file] != again[file] {
			t.Errorf("second run changed %s from\n%s\nto\n%s", file, builds[file], again[file])
		}
	}

	edited, added := addByHand(t, builds)
	kept, output, err := w.run(t, merged(c.files, edited))
	if err != nil {
		t.Fatalf("run after hand edits: %v\n%s", err, output)
	}
	done.ran("run after hand edits")
	survived := rules(t, kept)
	for at, values := range added {
		var all []string
		if rule := survived[at]; rule != nil {
			for _, key := range rule.AttrKeys() {
				all = append(all, literals(rule.Attr(key))...)
			}
		}
		for _, value := range values {
			if !slices.Contains(all, value) {
				t.Errorf("hand-written %q on //%s:%s was lost", value, at.pkg, at.name)
			}
		}
	}

	for _, file := range slices.Sorted(maps.Keys(c.files)) {
		content := c.files[file]
		base := path.Base(file)
		if isBuildFile(file) || base == "WORKSPACE" || base == "MODULE.bazel" {
			continue
		}
		if !utf8.ValidString(content) {
			done.skipped("damaging, deleting and renaming "+file, "not text")
			continue
		}
		named := false
		for at, rule := range generated {
			for _, key := range rule.AttrKeys() {
				for _, value := range literals(rule.Attr(key)) {
					named = named || key != "name" && references(at.pkg, value, file)
				}
			}
		}

		for _, damage := range []struct{ where, content string }{
			{"start", "\")]}>{[(<<< '''\n" + content},
			{"end", content + "\n\")]}>{[(<<< '''\n"},
		} {
			step := "syntax error at the " + damage.where + " of " + file
			damaged := maps.Clone(settled)
			damaged[file] = damage.content
			after, _, runErr := w.run(t, damaged)
			if runErr != nil {
				unchanged(t, "["+c.name+"] "+step, damaged, after)
				done.ran(step + " (refused, no BUILD file changed)")
				continue
			}
			done.ran(step)
			rerun := rules(t, after)
			for _, at := range sortedTargets(generated) {
				for _, key := range dependencyAttrs {
					var now []string
					if rule := rerun[at]; rule != nil {
						now = literals(rule.Attr(key))
					}
					for _, dep := range literals(generated[at].Attr(key)) {
						if !slices.Contains(now, dep) {
							t.Errorf("["+c.name+"] %s: //%s:%s lost %s from %s", step, at.pkg, at.name, dep, key)
						}
					}
				}
			}
		}

		if !named {
			done.skipped("deleting and renaming "+file, "no generated rule names it")
			continue
		}
		ext := path.Ext(file)
		renamed := maps.Clone(without(settled, file))
		renamed[strings.TrimSuffix(file, ext)+renameSuffix+ext] = content
		for _, change := range []struct {
			step  string
			files map[string]string
		}{
			{"deleting " + file, without(settled, file)},
			{"renaming " + file, renamed},
		} {
			after, said, runErr := w.run(t, change.files)
			step := change.step
			if runErr != nil {
				unchanged(t, "["+c.name+"] "+step, change.files, after)
				var listed string
				var listErr error
				after, listed, listErr = w.run(t, change.files, listing)
				if listErr != nil {
					done.refused(t, change.step, listed, listErr)
					continue
				}
				step += " (unresolved imports listed)"
				said += listed
			}
			done.ran(step)
			done.checked(t, change.step, runErr != nil, staleReferences(file, said, byHand, generated, rules(t, after)))
		}
	}
}

func Check(t *testing.T, language string, languages []string) {
	gazelle, err := runfiles.Rlocation(os.Getenv("GAZELLE"))
	if err != nil {
		t.Fatal(err)
	}
	expected := loadExpected(t, language, languages)
	cases := loadCases(t, language)
	for name := range expected {
		if !slices.ContainsFunc(cases, func(c testCase) bool { return c.name == name }) {
			t.Errorf("expected_failures.json names the unknown case %s", name)
		}
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			t.Parallel()
			checkCase(t, gazelle, c, expected[c.name])
		})
	}
}
