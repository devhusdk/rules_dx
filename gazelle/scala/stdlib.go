package scala

import (
	_ "embed"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
)

const scalaPackage = "scala"

//go:embed stdlib_packages.txt
var stdlibPackagesText string

//go:embed stdlib_members.txt
var stdlibMembersText string

var stdlibMembers = common.PackageSet(strings.Fields(stdlibMembersText)...)

var platformPackages = common.PackageSet(strings.Fields(stdlibPackagesText)...)

var externalPackages = []string{
	"scala.collection.compat",
	"scala.collection.parallel",
	"scala.reflect.api",
	"scala.reflect.runtime",
	"scala.tools",
	"scala.util.parsing",
	"scala.xml",
}

func DefaultImport(name string) string {
	full := scalaPackage + "." + name
	named := strings.TrimSuffix(full, ".*")
	if common.InPackages(named, externalPackages) || platformPackages[named] {
		return full
	}
	for {
		parent, _, _ := strings.CutLast(named, ".")
		if platformPackages[parent] {
			if stdlibMembers[named] {
				return full
			}
			return ""
		}
		named = parent
	}
}

func provided(c *config.Config, r *rule.Rule, name string) bool {
	if !common.InPackages(name, []string{"scala.reflect"}) {
		return false
	}
	version := common.WrittenString(r, "scala_version")
	if version == "" {
		version = projectVersion(c)
	}
	return strings.HasPrefix(version, "2.")
}

func IsStdLib(spec string) bool {
	return !common.InPackages(spec, externalPackages) &&
		(common.InPlatformPackages(spec, platformPackages) || common.IsJDKPlatform(spec))
}
