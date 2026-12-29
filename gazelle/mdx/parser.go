package mdx

import (
	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/broken"
)

func ParseImports(content []byte, dir string) []common.ImportRef {
	if common.UnbalancedBraces(content) {
		broken.Note(content)
	}
	set := common.RefSet{Dir: dir}
	for _, region := range extractESMRegions(content) {
		common.Scan(region, set.Add)
	}
	return set.Refs()
}
