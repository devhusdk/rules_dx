package invariants

import (
	"bytes"
	"errors"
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

	"github.com/bazelbuild/buildtools/build"
	"github.com/bazelbuild/rules_go/go/runfiles"
)

const (
	marker    = "//hand/written:marker"
	markerTag = "hand-written"
)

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

type target struct {
	pkg, name string
}

func loadCases(t *testing.T) []testCase {
	root := os.Getenv("TEST_SRCDIR")
	root = filepath.Join(root, os.Getenv("TEST_WORKSPACE"), "gazelle")
	var cases []testCase
	languages, err := os.ReadDir(root)
	if err != nil {
		t.Fatal(err)
	}
	for _, language := range languages {
		testdata := filepath.Join(root, language.Name(), "testdata")
		entries, listErr := os.ReadDir(testdata)
		if errors.Is(listErr, fs.ErrNotExist) || !language.IsDir() {
			continue
		}
		if listErr != nil {
			t.Fatal(listErr)
		}
		for _, entry := range entries {
			if !entry.IsDir() {
				continue
			}
			c := readCase(t, filepath.Join(testdata, entry.Name()))
			if c.files == nil {
				continue
			}
			c.name = language.Name() + "/" + entry.Name()
			cases = append(cases, c)
		}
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
	base := path.Base(file)
	return base == "BUILD" || base == "BUILD.bazel"
}

func (w workspace) run(t *testing.T, files map[string]string) (map[string]string, string, error) {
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
	cmd.Env = append(os.Environ(), "BUILD_WORKSPACE_DIRECTORY="+dir)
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

func checkCase(t *testing.T, gazelle string, c testCase) {
	w := workspace{gazelle: gazelle, args: c.args}
	builds, output, err := w.run(t, c.files)
	if err != nil {
		if c.fails {
			return
		}
		t.Fatalf("first run: %v\n%s", err, output)
	}
	settled := merged(c.files, builds)
	again, output, err := w.run(t, settled)
	if err != nil {
		t.Fatalf("second run: %v\n%s", err, output)
	}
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
	found := rules(t, kept)
	for at, values := range added {
		var all []string
		if rule := found[at]; rule != nil {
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
}

func TestInvariants(t *testing.T) {
	gazelle, err := runfiles.Rlocation(os.Getenv("GAZELLE"))
	if err != nil {
		t.Fatal(err)
	}
	for _, c := range loadCases(t) {
		t.Run(c.name, func(t *testing.T) {
			t.Parallel()
			checkCase(t, gazelle, c)
		})
	}
}
