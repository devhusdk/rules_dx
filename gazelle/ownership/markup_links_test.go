package ownership

import (
	"slices"
	"testing"
)

func TestMarkupLinks(t *testing.T) {
	for _, tc := range []struct {
		name, text string
		links      func(string) []string
		want       []string
	}{
		{"embedded", "`a <a.txt>`_ `b\n<b.txt>`__ :doc:`c <c>`", rstLinks, []string{"a.txt", "b.txt"}},
		{"targets", ".. _a: a.txt\n.. _b:\n   b.txt\n.. __: c.txt\n__ d.txt\n", rstLinks, []string{"a.txt", "b.txt", "c.txt", "d.txt"}},
		{"wrapped", "`a <docs/\n  b.txt>`_\n\n  .. _c: docs/\n     d.txt\n  .. _`e: f`: g.txt\r\n\n    text\n", rstLinks, []string{"docs/b.txt", "docs/d.txt", "g.txt"}},
		{"directives", ".. |a| image:: a.png\n   :target: b.txt\n.. figure:: c d.png\n.. include:: e.rst\n", rstLinks, []string{"a.png", "b.txt", "c d.png", "e.rst"}},
		{"escaped", "`a <a\\_b.txt>`_", rstLinks, []string{"a_b.txt"}},
		{"macros", "link:a.txt[] link:++b c.txt++[] xref:d.adoc#e[] <<f#g,h>>\ninclude::i.rb[]\n", asciidocLinks, []string{"a.txt", "b c.txt", "d.adoc#e", "f#g", "i.rb"}},
		{"images", ":imagesdir: img/\n\nimage::a.png[] image:b.png[]\n", asciidocLinks, []string{"a.png", "b.png", "img/a.png", "img/b.png"}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			got := slices.Compact(slices.Sorted(slices.Values(tc.links(tc.text))))
			if !slices.Equal(got, tc.want) {
				t.Errorf("got %q, want %q", got, tc.want)
			}
		})
	}
}
