package common

import "slices"

type ImportOrigin struct {
	Packages []string
	Rooted   bool
	Implied  bool
}

func MergeOrigins(origins []ImportOrigin, more ...ImportOrigin) []ImportOrigin {
	for _, origin := range more {
		if !slices.ContainsFunc(origins, func(o ImportOrigin) bool {
			return o.Rooted == origin.Rooted && o.Implied == origin.Implied && slices.Equal(o.Packages, origin.Packages)
		}) {
			origins = append(origins, origin)
		}
	}
	return origins
}
