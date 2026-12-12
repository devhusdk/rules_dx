package ownership

import (
	"testing"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
)

func TestNames(t *testing.T) {
	for name, f := range map[string]func(string) bool{
		"CMakeLists.txt":  isCMake,
		"toolchain.cmake": isCMake,
		"main.bicep":      isBicep,
		"prod.bicepparam": isBicep,
		"guide.adoc":      isAsciiDoc,
		"guide.asciidoc":  isAsciiDoc,
		"guide.rst":       isRst,
		"guide.rest":      isRst,
		"query.sql":       isSQL,
		"greet.f90":       isFortran,
		"legacy.f":        isFortran,
	} {
		if !f(name) {
			t.Errorf("%s should match", name)
		}
	}
	for name, f := range map[string]func(string) bool{
		"cmakelists.txt":  isCMake,
		"main.bicep.json": isBicep,
		"key.asc":         isAsciiDoc,
		"guide.rst.txt":   isRst,
		"query.sql.gz":    isSQL,
		"greet.f90.bak":   isFortran,
	} {
		if f(name) {
			t.Errorf("%s should not match", name)
		}
	}
}

func TestDockerfileNames(t *testing.T) {
	for _, name := range []string{
		"Dockerfile",
		"Containerfile",
		"Dockerfile.dev",
		"Dockerfile.go",
		"Dockerfile.prebuilt",
		"Containerfile.ci",
		"app.Dockerfile",
		"app.dockerfile",
		"app.Containerfile",
		"app.containerfile",
	} {
		if !isDockerfile(name) {
			t.Errorf("%s should match", name)
		}
	}
	for _, name := range []string{
		"Dockerfile.dockerignore",
		"app.dockerignore",
		".dockerignore",
		"Dockerfile-dev",
		"dockerfile",
		"Dockerfile.",
		".Dockerfile",
		"Dockerfiles",
		"README.md",
		"dockerfile.md",
		"containerfile.md",
		"dockerfile_notes.md",
		"app.DOCKERFILE",
	} {
		if isDockerfile(name) {
			t.Errorf("%s should not match", name)
		}
	}
}

func TestYAMLSniff(t *testing.T) {
	for _, c := range []struct {
		head string
		f    func([]byte) bool
		want bool
	}{
		{"---\n- name: Site\n  hosts: all\n", isAnsiblePlaybook, true},
		{"- hosts: web\n", isAnsiblePlaybook, true},
		{"- name: task\n  debug:\n    msg: x\n", isAnsiblePlaybook, false},
		{"key: value\n", isAnsiblePlaybook, false},
		{"AWSTemplateFormatVersion: \"2010-09-09\"\n", isCloudFormation, true},
		{"# c\nResources:\n  B:\n", isCloudFormation, true},
		{"  Resources:\n", isCloudFormation, false},
		{"key: value\n", isCloudFormation, false},
		{"module greet\nend module greet\n", isFortranModule, true},
		{"program main\nend program main\n", isFortranModule, false},
		{"  PROGRAM calc_test\nEND PROGRAM\n", isFortranModule, false},
	} {
		if got := c.f([]byte(c.head)); got != c.want {
			t.Errorf("%q: got %v, want %v", c.head, got, c.want)
		}
	}
}

func TestOCIStale(t *testing.T) {
	images := []string{"app"}
	wrapper := func(name, image string) *rule.Rule {
		r := rule.NewRule(ociQualityKind, name)
		r.SetAttr("image", image)
		return r
	}
	if ociStale(wrapper("app_quality", ":app"), images) {
		t.Error("wrapper of a declared image should not be stale")
	}
	if !ociStale(wrapper("gone_quality", ":gone"), images) {
		t.Error("wrapper of a removed image should be stale")
	}
	if ociStale(wrapper("gone_quality", ":other"), images) {
		t.Error("wrapper of another target should not be stale")
	}
	if ociStale(wrapper("app", ":app"), images) {
		t.Error("rule without the quality suffix should not be stale")
	}
}

func TestFortranUses(t *testing.T) {
	for _, c := range []struct {
		src  string
		want bool
	}{
		{"module greet\nend module greet\n", true},
		{"module a\n  use, intrinsic :: iso_fortran_env\n  USE ISO_C_BINDING\n  use :: ieee_arithmetic\nend module a\n", true},
		{"module a\n  use b\nend module a\n", false},
		{"module a\n  use :: b, only: f\nend module a\n", false},
		{"module a\n  use, non_intrinsic :: iso_c_binding\nend module a\n", false},
		{"      subroutine s\n      use b\n      end\n", false},
	} {
		if got := fortranUsesOnlyIntrinsics([]byte(c.src)); got != c.want {
			t.Errorf("%q: got %v, want %v", c.src, got, c.want)
		}
	}
}

func TestLockCheckStale(t *testing.T) {
	check := func(name, set string) *rule.Rule {
		r := rule.NewRule(lockCheckKind, name)
		r.SetAttr("set", set)
		return r
	}
	if !lockCheckStale(check("web_lock_check", "web"), true) {
		t.Error("a generated check absent from the lock sets should be stale")
	}
	if lockCheckStale(check("web_lock_check", "web"), false) {
		t.Error("without the lock sets no check should be stale")
	}
	if lockCheckStale(check("custom", "web"), true) {
		t.Error("a handwritten check should not be stale")
	}
}

func TestRelativeTo(t *testing.T) {
	for _, c := range []struct{ owner, dir, want string }{
		{"", "", ""},
		{"", "php", "php"},
		{"php", "php", ""},
		{"jvm", "jvm/scala3", "scala3"},
	} {
		if got := relativeTo(c.owner, c.dir); got != c.want {
			t.Errorf("relativeTo(%q, %q) = %q, want %q", c.owner, c.dir, got, c.want)
		}
	}
}
