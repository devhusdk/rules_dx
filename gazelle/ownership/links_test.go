package ownership

import (
	"slices"
	"testing"
)

func TestLinkedPath(t *testing.T) {
	for _, tc := range []struct {
		name, page, markdown string
		want                 []string
	}{
		{"beside the page", "docs/a.md", "[b](b.txt)", []string{"docs/b.txt"}},
		{"above the page", "docs/a.md", "![b](../b.svg)", []string{"b.svg"}},
		{"from the root", "docs/a.md", "[b](/b.txt)", []string{"b.txt"}},
		{"outside the repository", "docs/a.md", "[b](../../b.txt)", nil},
		{"title, query and fragment", "a.md", "[b](b.txt?raw=true#top \"B\")", []string{"b.txt"}},
		{"escaped", "a.md", "[b](b%20c.txt) [d](<d e.txt>) [f](f&amp;g.txt)", []string{"b c.txt", "d e.txt", "f&g.txt"}},
		{"reference", "a.md", "[b]\n\n[b]: LICENSE", []string{"LICENSE"}},
		{"inline HTML", "a.md", "x <a href=\"b.txt\">b</a>", []string{"b.txt"}},
		{"HTML block", "a.md", "<picture>\n<source srcset=\"b.png 1x, c.png 2x\">\n<img src=\"d.png\">\n</picture>", []string{"b.png", "c.png", "d.png"}},
		{"elsewhere", "a.md", "[b](https://example.com/b) [c](mailto:c@example.com) [d](//example.com/d) [e](#e)", nil},
		{"code", "a.md", "`[b](b.txt)`\n\n```\n[c](c.txt)\n```", nil},
	} {
		t.Run(tc.name, func(t *testing.T) {
			var got []string
			for _, link := range markdownLinks([]byte(tc.markdown)) {
				if file, inside := linkedPath(tc.page, link, "."); inside && !slices.Contains(got, file) {
					got = append(got, file)
				}
			}
			slices.Sort(got)
			if !slices.Equal(got, tc.want) {
				t.Errorf("got %q, want %q", got, tc.want)
			}
		})
	}
}
