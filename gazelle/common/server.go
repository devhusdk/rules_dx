package common

import (
	"path"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
)

const serverName = "server"

func ServerOf(args language.GenerateArgs, kind string, apps []string, taken ...string) (name, app string) {
	taken = append(slices.Clone(apps), taken...)
	for _, r := range args.OtherGen {
		taken = append(taken, r.Name())
	}
	for _, file := range args.RegularFiles {
		taken = append(taken, strings.TrimSuffix(file, path.Ext(file)))
	}
	if args.File != nil {
		for _, r := range args.File.Rules {
			started, local := LocalSource(args.Rel, r.AttrString("app"))
			switch {
			case r.Kind() != kind || !local || !slices.Contains(apps, started):
				taken = append(taken, r.Name())
			case r.Name() == serverName || r.Name() == started+"_"+serverName:
				return r.Name(), started
			default:
				return "", ""
			}
		}
	}
	if slices.Contains(taken, serverName) {
		return apps[0] + "_" + serverName, apps[0]
	}
	return serverName, apps[0]
}

func WrittenServers(file *rule.File, kind string, written func(name, app string, r *rule.Rule) *rule.Rule) []*rule.Rule {
	if file == nil {
		return nil
	}
	var servers []*rule.Rule
	for _, r := range file.Rules {
		app, local := LocalSource(file.Pkg, r.AttrString("app"))
		if r.Kind() == kind && local && app != "" && (r.Name() == serverName || r.Name() == app+"_"+serverName) {
			servers = append(servers, written(r.Name(), app, r))
		}
	}
	return servers
}
