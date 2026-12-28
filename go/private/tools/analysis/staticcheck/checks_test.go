package staticcheck

import (
	"os"
	"path/filepath"
	"reflect"
	"slices"
	"strings"
	"testing"

	"github.com/pelletier/go-toml/v2"
	"golang.org/x/tools/go/analysis"
	"honnef.co/go/tools/config"
)

var names = []string{"S1000", "SA1000", "SA9003", "ST1000", "ST1003", "U1000"}

func sorted(set map[string]bool) []string {
	var out []string
	for name, on := range set {
		if on {
			out = append(out, name)
		}
	}
	slices.Sort(out)
	return out
}

func TestSelectChecks(t *testing.T) {
	cases := []struct {
		name  string
		rules []string
		want  []string
	}{
		{"all", []string{"all"}, names},
		{"star", []string{"*"}, names},
		{"negation", []string{"all", "-ST1000", "-U1000"}, []string{"S1000", "SA1000", "SA9003", "ST1003"}},
		{"category glob", []string{"S*"}, []string{"S1000"}},
		{"prefix glob", []string{"SA*", "ST1*"}, []string{"SA1000", "SA9003", "ST1000", "ST1003"}},
		{"number glob", []string{"SA9*"}, []string{"SA9003"}},
		{"name", []string{"st1003"}, []string{"ST1003"}},
		{"later wins", []string{"-ST1003", "ST1003"}, []string{"ST1003"}},
	}
	for _, c := range cases {
		if got := sorted(selectChecks(names, c.rules)); !reflect.DeepEqual(got, c.want) {
			t.Errorf("%s: got %v, want %v", c.name, got, c.want)
		}
	}
}

func writeConf(t *testing.T, body string) string {
	t.Helper()
	path := filepath.Join(t.TempDir(), "staticcheck.conf")
	if err := os.WriteFile(path, []byte(body), 0o644); err != nil {
		t.Fatal(err)
	}
	return path
}

func TestInherit(t *testing.T) {
	cfg, err := loadConfig(writeConf(t, `checks = ["inherit", "ST1003"]`))
	if err != nil {
		t.Fatal(err)
	}
	if !slices.Contains(cfg.Checks, "SA*") || cfg.Checks[len(cfg.Checks)-1] != "ST1003" {
		t.Errorf("checks = %v", cfg.Checks)
	}
	if !slices.Contains(names2(selectAnalyzers(cfg)), "ST1003") || slices.Contains(names2(selectAnalyzers(cfg)), "ST1000") {
		t.Error("ST1003 must be on and ST1000 must stay off the inherited default")
	}
}

func TestInitialismsFromFile(t *testing.T) {
	cfg, err := loadConfig(writeConf(t, `initialisms = ["inherit", "HttpServer"]`))
	if err != nil {
		t.Fatal(err)
	}
	if !slices.Contains(cfg.Initialisms, "HttpServer") || !slices.Contains(cfg.Initialisms, "HTTP") {
		t.Errorf("initialisms = %v", cfg.Initialisms)
	}
	other, err := loadConfig(writeConf(t, `initialisms = ["XYZ"]`))
	if err != nil {
		t.Fatal(err)
	}
	if !reflect.DeepEqual(other.Initialisms, []string{"XYZ"}) {
		t.Errorf("initialisms = %v", other.Initialisms)
	}
}

func TestBadConfig(t *testing.T) {
	if _, err := loadConfig(writeConf(t, `checks = `)); err == nil {
		t.Error("want a parse error")
	}
	if _, err := loadConfig(filepath.Join(t.TempDir(), "missing.conf")); err == nil {
		t.Error("want an error for a missing file")
	}
}

func names2(list []*analysis.Analyzer) []string {
	var out []string
	for _, a := range list {
		out = append(out, a.Name)
	}
	return out
}

func TestConfigListsSingleChecks(t *testing.T) {
	path := filepath.Join(os.Getenv("TEST_SRCDIR"), os.Getenv("TEST_WORKSPACE"), os.Getenv("CONFIG_CONF"))
	data, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	var own config.Config
	if err = toml.Unmarshal(data, &own); err != nil {
		t.Fatal(err)
	}
	known := map[string]bool{}
	for _, a := range allAnalyzers() {
		known[a.Analyzer.Name] = true
	}
	for _, check := range own.Checks {
		if !known[check] {
			t.Errorf("config.conf lists %q, which is not a single known check", check)
		}
	}
	profile, err := loadConfig(path)
	if err != nil {
		t.Fatal(err)
	}
	got := names2(selectAnalyzers(profile))
	want := slices.Clone(own.Checks)
	slices.Sort(got)
	slices.Sort(want)
	if !reflect.DeepEqual(got, want) {
		t.Errorf("config.conf runs:\n%v\nwant exactly the listed checks:\n%v", got, want)
	}
}

func TestQuickfixAnalyzersAreLoaded(t *testing.T) {
	if !slices.Contains(names2(selectAnalyzers(config.Config{Checks: []string{"QF*"}})), "QF1001") {
		t.Error("QF1001 should load from the quickfix set")
	}
}

func TestUnknownChecksAndKeysAreRejected(t *testing.T) {
	for name, tc := range map[string]struct{ body, want string }{
		"check":   {`checks = ["SA10001"]`, "SA10001"},
		"negated": {`checks = ["inherit", "-SA10001"]`, "-SA10001"},
		"glob":    {`checks = ["XY*"]`, "XY*"},
		"key":     {`check = ["SA1000"]`, "check"},
	} {
		err := configure(writeConf(t, tc.body))
		if err == nil || !strings.Contains(err.Error(), tc.want) {
			t.Errorf("%s: want an error naming %q, got %v", name, tc.want, err)
		}
	}
	if err := configure(writeConf(t, `checks = ["all", "-ST1000", "SA*", "u1000", "inherit"]`)); err != nil {
		t.Error(err)
	}
}
