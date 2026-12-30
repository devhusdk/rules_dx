package common

import (
	"slices"
	"testing"
)

func TestJSOwnPaths(t *testing.T) {
	for _, c := range []struct {
		name string
		src  string
		want []string
	}{
		{"join", `path.join(__dirname, "key.pem")`, []string{"key.pem"}},
		{"join parents", `path.resolve(__dirname, "..", "..", "lib/a.js")`, []string{"../../lib/a.js"}},
		{"template", "fs.readFileSync(`${__dirname}/cert.pem`)", []string{"cert.pem"}},
		{"concat", `fs.readFileSync(__dirname + "/fixtures/a.txt")`, []string{"fixtures/a.txt"}},
		{"module url", `new URL("../data.bin", import.meta.url)`, []string{"../data.bin"}},
		{"bare module url", `new URL("LICENSE", import.meta.url).pathname`, []string{"LICENSE"}},
		{"file url", `const here = path.dirname(fileURLToPath(import.meta.url)); join(here, "a.md")`, []string{"a.md"}},
		{"own dirname", `const __filename = fileURLToPath(import.meta.url); const __dirname = dirname(__filename); join(__dirname, "a.md")`, []string{"a.md"}},
		{"import meta dirname", `join(import.meta.dirname, "a.md")`, []string{"a.md"}},
		{"constant root", `const root = path.join(__dirname, "../.."); path.join(root, "tests/helpers/esm.ts")`, []string{"../../tests/helpers/esm.ts"}},
		{"literal", `fs.readFileSync("tests/key.pem")`, nil},
		{"variable part", `path.join(__dirname, name)`, nil},
		{"absolute part", `path.join(__dirname, "/etc/passwd")`, nil},
		{"reassigned", `let dir = __dirname; dir = other; join(dir, "a.md")`, nil},
		{"shadowed", `const __dirname = other; join(__dirname, "a.md")`, nil},
		{"working folder", `path.join(process.cwd(), "tests/key.pem")`, []string{workingDir + "/tests/key.pem"}},
		{"folder url", `join(fileURLToPath(new URL("./fixtures/", import.meta.url)), "a.txt")`, []string{"fixtures/a.txt"}},
		{"worker", `new Worker(new URL("./run.js", import.meta.url))`, nil},
		{"file itself", `fs.readFileSync(__filename)`, nil},
		{"other join", `parts.join(__dirname, "a.md")`, nil},
	} {
		if got := JSOwnPaths([]byte(c.src)); !slices.Equal(got, c.want) {
			t.Errorf("%s: JSOwnPaths(%q) = %q, want %q", c.name, c.src, got, c.want)
		}
	}
}
