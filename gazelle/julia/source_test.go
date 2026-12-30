package julia

import (
	"fmt"
	"strings"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common/broken"
)

func TestParseSource(t *testing.T) {
	for _, tc := range []struct{ name, content, want string }{
		{"empty", "", "false [] []"},
		{"script", "using Greet\nprintln(greet())\n", "false [Greet] []"},
		{"main entry", "function (@main)(args)\n    return 0\nend\n", "true [] []"},
		{"named main", "main(args) = 0\n", "false [] []"},
		{"program file", "if abspath(PROGRAM_FILE) == @__FILE__\n    main()\nend\n", "true [] []"},
		{"program file last", "@__FILE__() === realpath(PROGRAM_FILE) && main()\n", "true [] []"},
		{"program file wrapped", "if abspath(PROGRAM_FILE) ==\n    abspath(@__FILE__)\n    main()\nend\n", "true [] []"},
		{"same file", "samefile(PROGRAM_FILE, @__FILE__) && main()\n", "true [] []"},
		{"program file printed", "println(PROGRAM_FILE)\nfile = @__FILE__\nfile == \"\"\n", "false [] []"},
		{"comments", "# @main\n#= outer #= @main =# using A =#\nx = 1 # using B\n", "false [] []"},
		{"text", "x = \"\"\"\n@main \"quoted\"\nusing A\n\"\"\"\ny = raw\"\\\" @main\"\nz = `echo @main`\n", "false [] []"},
		{"interpolation", "x = \"$(f(\")\", \"@main\")) @main\"\nusing A\n", "false [A] []"},
		{"characters", "q = '\"'\nusing A\nr = '\\''\nusing B\ns = x'\nusing C\n", "false [A B C] []"},
		{"imports", "using Zoo, Alpha.Inner, .Local, ..Parent, Base.Threads\nimport Alpha: one,\n    two\nimport Beta as B, Core\nimport Main\n", "false [Alpha Beta Zoo] []"},
		{"imports over lines", "using Alpha,\n    Beta\nGamma\n", "false [Alpha Beta] []"},
		{"imports in a line", "using Alpha; using Beta; Gamma\n", "false [Alpha Beta] []"},
		{"includes", "include(\"a.jl\")\ninclude(joinpath(@__DIR__, \"lib\", \"b.jl\"))\ninclude(joinpath(\"c.jl\"))\nBase.include(@__MODULE__,\n    \"d.jl\")\n", "false [] [a.jl lib/b.jl c.jl d.jl]"},
		{"computed includes", "include(file)\ninclude(\"$name.jl\")\ninclude(joinpath(dir, \"a.jl\"))\ninclude(raw\"a.jl\")\ninclude(\n", "false [] [? ? ? ? ?]"},
		{"unfinished", "x = \"$(\n", "false [] []"},
		{"unfinished comment", "#= using A", "false [] []"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			parsed := parseSource([]byte(tc.content))
			var files []string
			for _, included := range parsed.includes {
				if included.literal {
					files = append(files, included.file)
				} else {
					files = append(files, "?")
				}
			}
			if got := fmt.Sprintf("%v %v [%s]", parsed.program, parsed.imports, strings.Join(files, " ")); got != tc.want {
				t.Errorf("parseSource = %s, want %s", got, tc.want)
			}
		})
	}
}

func TestParseSourceNotesBrokenSources(t *testing.T) {
	for _, tc := range []struct {
		content string
		want    bool
	}{
		{"f(x) = [x' for x in \"$(g(\"(\"))\"]\nc = '('\n# (\n#= [ =#\n", false},
		{"T{Int}(:(a[1]))\n", false},
		{")]}\nusing A\n", true},
		{"f(1]\n", true},
		{"g(1\n", true},
		{"x = \"open\n", true},
		{"x = \"$(f(\"\n", true},
		{"#= open\n", true},
	} {
		parseSource([]byte(tc.content))
		if got := broken.Is([]byte(tc.content)); got != tc.want {
			t.Errorf("%q noted as broken = %v, want %v", tc.content, got, tc.want)
		}
	}
}
