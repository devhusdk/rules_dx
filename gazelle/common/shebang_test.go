package common

import "testing"

func TestShebang(t *testing.T) {
	for content, want := range map[string]string{
		"":                                      "",
		"print 1;\n#!/usr/bin/perl\n":           "",
		"#!\n":                                  "",
		"#!/usr/bin/perl":                       "perl",
		"\xef\xbb\xbf#!/usr/bin/perl\n":         "perl",
		"#! /usr/local/bin/perl5.40 -w\r\n":     "perl5.40",
		"#!/usr/bin/env perl\r\nprint 1;\n":     "perl",
		"#!/usr/bin/env -S perl -T\n":           "perl",
		"#!/usr/bin/env -Snode --no-warnings\n": "node",
		"#!/usr/bin/env -S NO_COLOR=1 node\n":   "node",
		"#!/usr/bin/env\nnode\n":                "",
	} {
		if got := Shebang([]byte(content)); got != want {
			t.Errorf("Shebang(%q) = %q, want %q", content, got, want)
		}
	}
}
