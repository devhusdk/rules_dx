package scala

import (
	_ "embed"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"
)

//go:embed stdlib_packages.txt
var stdlibPackagesText string

var platformPackages = common.PackageSet(strings.Fields(stdlibPackagesText)...)

var externalPackages = []string{
	"scala.collection.parallel",
	"scala.reflect.api",
	"scala.reflect.runtime",
	"scala.tools",
	"scala.util.parsing",
	"scala.xml",
}

func IsStdLib(spec string) bool {
	return !common.InPackages(spec, externalPackages) &&
		(common.InPlatformPackages(spec, platformPackages) || common.IsJDKPlatform(spec))
}
