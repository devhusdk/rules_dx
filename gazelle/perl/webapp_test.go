package perl

import (
	"slices"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common/fixture"

	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
)

func TestTheSettingsOfAWebAppAreFound(t *testing.T) {
	names := []string{"config.yml", "my_app.conf", "my_app.production.yml", "my_app.yml", "my_app_old.yml", "my_app-admin.yml", "other.yml", "shopApp.yml"}
	for _, tc := range []struct {
		name, module, content string
		want                  []string
	}{
		{"mojo starter", "MyApp", "package MyApp;\nuse Mojo::Base 'Mojolicious', -signatures;\nsub startup ($self) {\n  my $config = $self->plugin('NotYAMLConfig');\n}\n1;\n", []string{"my_app.production.yml", "my_app.yml"}},
		{"mojo config", "MyApp", "sub startup {\n  my $self = shift;\n  $self->plugin('Config');\n}\n", []string{"my_app.conf"}},
		{"plugin with options", "MyApp", "sub startup {\n  my $self = shift;\n  $self->plugin(Config => {default => {a => 1}});\n}\n", []string{"my_app.conf"}},
		{"nested class", "MyApp::Admin", "sub startup {\n  shift->plugin('NotYAMLConfig');\n}\n", []string{"my_app-admin.yml"}},
		{"class in lower case", "shopApp", "sub startup {\n  shift->plugin('NotYAMLConfig');\n}\n", []string{"shopApp.yml"}},
		{"another plugin", "MyApp", "sub startup {\n  shift->plugin('DefaultHelpers');\n}\n", nil},
		{"dancer", "MyApp", "package MyApp;\nuse Dancer2;\nget '/' => sub { template 'index' };\ntrue;\n", []string{"config.yml"}},
		{"no web app", "MyApp", "package MyApp;\n1;\n", nil},
	} {
		t.Run(tc.name, func(t *testing.T) {
			named := settingsOf(tc.module, []byte(tc.content))
			got := slices.DeleteFunc(slices.Clone(names), func(name string) bool { return !named(name) })
			if !slices.Equal(got, tc.want) {
				t.Errorf("settings = %q, want %q", got, tc.want)
			}
		})
	}
}

func TestOnlyNamedModulesHaveSettings(t *testing.T) {
	root := t.TempDir()
	mojo := "sub startup {\n  shift->plugin('Config');\n}\n"
	fixture.WriteAll(t, root, map[string]string{"lib/.pm": mojo, "lib/MyApp.pm": mojo})
	args := language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: root, RegularFiles: []string{".conf", "my_app.conf"}}
	for name, tc := range map[string]struct {
		src  string
		want []string
	}{
		"a module":              {"lib/MyApp.pm", []string{"my_app.conf"}},
		"a file without a name": {"lib/.pm", nil},
	} {
		t.Run(name, func(t *testing.T) {
			got, err := settingsFiles(args, []string{tc.src})
			if err != nil || !slices.Equal(got, tc.want) {
				t.Errorf("settingsFiles = %q, %v, want %q", got, err, tc.want)
			}
		})
	}
}
