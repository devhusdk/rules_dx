package twirl

import (
	"slices"
	"testing"
)

func TestParse(t *testing.T) {
	for _, tc := range []struct {
		name, content        string
		imports, notImported []string
	}{
		{"an import line", "@import models.User\n<p></p>\n", []string{"models.User"}, nil},
		{"an import after the parameters", "@(id: Int)\n@import models.User\n<p></p>\n", []string{"models.User"}, nil},
		{"a commented import", "@* @import models.User *@\n<p></p>\n", nil, []string{"models.User"}},
		{"a comment before the parameters", "@* a page *@\n@(user: models.User)\n", []string{"models.User"}, nil},
		{"a parameter type", "@(user: models.User)(implicit form: api.Form)\n", []string{"api.Form", "models.User"}, nil},
		{"a constructor", "@this(helper: lib.Helper)\n@(user: models.User)\n", []string{"lib.Helper", "models.User"}, nil},
		{"a default value with a bracket", "@(text: String = \")\", user: models.User)\n", []string{"models.User"}, nil},
		{"an unclosed list", "@(user: models.User\n", nil, nil},
		{"another template", "@views.html.main(\"Home\") {\n}\n", []string{"views.html.main"}, nil},
	} {
		t.Run(tc.name, func(t *testing.T) {
			got := Parse([]byte(tc.content)).Imports
			for _, name := range tc.imports {
				if !slices.Contains(got, name) {
					t.Errorf("imports = %v, want %s among them", got, name)
				}
			}
			for _, name := range tc.notImported {
				if slices.Contains(got, name) {
					t.Errorf("imports = %v, want no %s", got, name)
				}
			}
		})
	}
}

func TestImportNames(t *testing.T) {
	got := importNames([]string{"models._", "views.%format%._", "models._"}, []string{"html", "txt"})
	if want := []string{"models.*", "views.html.*", "views.txt.*"}; !slices.Equal(got, want) {
		t.Errorf("import names = %v, want %v", got, want)
	}
}
