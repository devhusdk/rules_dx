package kotlin

import (
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/java/stdlibcheck"
)

func TestStdlibPackagesMatchPinnedKotlinStdlib(t *testing.T) {
	want := make(map[string]bool)
	stdlibcheck.ClassPackages(t, "KOTLIN_STDLIB_JAR", want)
	stdlibcheck.SourcePackages(t, "KOTLIN_STDLIB_SOURCES_JAR", ".kt", want)
	stdlibcheck.Check(t, "gazelle/kotlin/stdlib_packages.txt", stdlibPackagesText, want, externalPackages)
}
