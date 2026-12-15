package kotlin

import (
	_ "embed"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"
)

//go:embed stdlib_packages.txt
var stdlibPackagesText string

var platformPackages = common.PackageSet(strings.Fields(stdlibPackagesText)...)

var externalPackages = []string{
	"kotlin.reflect.full",
	"kotlin.reflect.jvm",
	"kotlin.script",
	"kotlin.test",
}

func IsStdLib(spec string) bool {
	return !common.InPackages(spec, externalPackages) &&
		(common.InPlatformPackages(spec, platformPackages) || common.IsJDKPlatform(spec))
}
