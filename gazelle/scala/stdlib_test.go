package scala

import (
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common"
)

func TestPlatformPackagesAreNotExternal(t *testing.T) {
	if !IsStdLib("scala.collection") {
		t.Error("scala.collection is not in the standard library")
	}
	for pkg := range platformPackages {
		if common.InPackages(pkg, externalPackages) {
			t.Errorf("%s ships in the pinned standard library but the external package list excludes it", pkg)
		}
	}
}

func TestCollectionCompatComesFromItsArtifact(t *testing.T) {
	if IsStdLib("scala.collection.compat") {
		t.Error("a wildcard import of scala.collection.compat must keep the dep on scala-collection-compat")
	}
}
