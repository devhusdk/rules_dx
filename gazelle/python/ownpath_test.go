package python

import (
	"slices"
	"testing"
)

func TestOwnPaths(t *testing.T) {
	for _, c := range []struct {
		name string
		src  string
		want []string
	}{
		{"os.path", `open(os.path.join(os.path.dirname(__file__), "data", "a.json"))`, []string{"data/a.json"}},
		{"abspath root", "HERE = os.path.dirname(os.path.abspath(__file__))\nopen(os.path.join(HERE, '..', 'a.txt'))", []string{"../a.txt"}},
		{"pathlib", `(Path(__file__).parent / "a.json").read_text()`, []string{"a.json"}},
		{"pathlib chain", `pathlib.Path(__file__).resolve().parents[1] / "conf" / "a.toml"`, []string{"../conf/a.toml"}},
		{"joinpath", `Path(__file__).parent.joinpath("fixtures", "a.csv")`, []string{"fixtures/a.csv"}},
		{"with_name", `Path(__file__).with_name("a.yaml")`, []string{"a.yaml"}},
		{"literal", `open("tests/a.json")`, nil},
		{"variable part", `os.path.join(os.path.dirname(__file__), name)`, nil},
		{"reassigned", "HERE = Path(__file__).parent\nHERE = other\nHERE / 'a'", nil},
		{"file itself", `open(__file__)`, nil},
		{"absolute part", `os.path.join(os.path.dirname(__file__), "/etc/a")`, nil},
	} {
		if got := ownPaths([]byte(c.src)); !slices.Equal(got, c.want) {
			t.Errorf("%s: ownPaths(%q) = %q, want %q", c.name, c.src, got, c.want)
		}
	}
}
