package twirl

import (
	"testing"

	"github.com/bazelbuild/bazel-gazelle/config"
)

func TestTemplateName(t *testing.T) {
	for file, want := range map[string][2]string{
		"index.scala.html":                 {"html", "index"},
		"mail/welcome.scala.txt":           {"mail.txt", "welcome"},
		"views/index.scala.html":           {"views.html", "index"},
		"views/users/list.scala.xml":       {"views.xml.users", "list"},
		"shop/views/users/list.scala.html": {"shop.views.html.users", "list"},
	} {
		t.Run(file, func(t *testing.T) {
			if pkg, object := templateName(file); pkg != want[0] || object != want[1] {
				t.Errorf("template name = %s, %s, want %s, %s", pkg, object, want[0], want[1])
			}
		})
	}
}

func TestTemplatePackage(t *testing.T) {
	c := &config.Config{RepoRoot: t.TempDir(), Exts: map[string]any{}}
	for rel, want := range map[string]string{
		"":                               "",
		"src/main/twirl":                 "",
		"core/src/main/twirl/shop/mail":  "shop.mail",
		"src/main/scala-2.13/shop/views": "shop.views",
		"app/views":                      "views",
		"web/app/shop/views/users":       "shop.views.users",
		"web/views/users":                "views.users",
		"web/pages":                      "",
	} {
		t.Run(rel, func(t *testing.T) {
			if got := templatePackage(c, rel); got != want {
				t.Errorf("template package = %q, want %q", got, want)
			}
		})
	}
}
