package scala

import (
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/java/stdlibcheck"
)

func TestStdlibPackagesMatchPinnedScalaLibraries(t *testing.T) {
	want := make(map[string]bool)
	stdlibcheck.ClassPackages(t, "SCALA3_LIBRARY_JAR", want)
	stdlibcheck.ClassPackages(t, "SCALA_LIBRARY_JAR", want)
	stdlibcheck.Check(t, "gazelle/scala/stdlib_packages.txt", stdlibPackagesText, want, externalPackages)
}
