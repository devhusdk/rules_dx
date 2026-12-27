package kotlin

import (
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common"
)

func TestPlatformPackagesAreNotExternal(t *testing.T) {
	if !IsStdLib("kotlin.collections") {
		t.Error("kotlin.collections is not in the standard library")
	}
	for pkg := range platformPackages {
		if common.InPackages(pkg, externalPackages) {
			t.Errorf("%s ships in the pinned standard library but the external package list excludes it", pkg)
		}
	}
}
