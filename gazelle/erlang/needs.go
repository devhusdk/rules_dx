package erlang

import (
	"slices"

	"github.com/devhusdk/rules_dx/gazelle/erlang/otp"
)

func AppNeeds(root string, files []string) (map[string]bool, error) {
	sources, own := newReader(root), ownHeaders(files)
	refs, _, err := sources.scanApp(files, own, macros{})
	if err != nil {
		return nil, err
	}
	sources.sure = true
	sure, err := sources.scan(files, own, macros{})
	if err != nil {
		return nil, err
	}
	return needs(refs, sure), nil
}

func PossibleNeeds(content []byte) map[string]bool {
	return needs(ParseRefs(content), Refs{})
}

func needs(refs, sure Refs) map[string]bool {
	out := make(map[string]bool)
	for _, module := range refs.Modules {
		out[module] = slices.Contains(sure.Modules, module)
	}
	required := includedApps(sure.IncludeLibs)
	for _, app := range includedApps(refs.IncludeLibs) {
		if !otp.IsApp(app) {
			out[appImport(app)] = slices.Contains(required, app)
		}
	}
	return out
}
