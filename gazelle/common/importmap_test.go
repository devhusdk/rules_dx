package common

import (
	"maps"
	"slices"
	"testing"
)

func TestImportMapNames(t *testing.T) {
	const manifest = "{}"
	const entries = `<?php
/** 'documented' => [] */
return [
    'app' => ['path' => './assets/app.js', 'entrypoint' => true],
    // 'commented' => ['version' => '1.0.0'],
    "@hotwired/stimulus" => array('version' => '3.2.2'),
    'bootstrap/js/dist/modal' => [
        'version' => '5.3.8',
    ],
];
`
	names := []string{"@hotwired/stimulus", "app", "bootstrap/js/dist/modal"}
	for _, tc := range []struct {
		name, rel string
		files     map[string]string
		want      []string
	}{
		{"folder below the app", "assets/js/form", map[string]string{"importmap.php": entries}, names},
		{"app root", "", map[string]string{"importmap.php": entries}, names},
		{"app inside an npm project", "shop/assets", map[string]string{"shop/importmap.php": entries, "package.json": manifest}, names},
		{"app with npm packages", "assets", map[string]string{"importmap.php": entries, "package.json": manifest}, nil},
		{"npm package inside the app", "assets/js", map[string]string{"importmap.php": entries, "assets/js/package.json": manifest}, nil},
		{"no import map", "assets", nil, nil},
		{"import map of another app", "assets", map[string]string{"shop/importmap.php": entries}, nil},
	} {
		t.Run(tc.name, func(t *testing.T) {
			read, err := ImportMapNames(buildCodeRepo(t, tc.files), tc.rel)
			if got := slices.Sorted(maps.Keys(read)); err != nil || !slices.Equal(got, tc.want) {
				t.Errorf("ImportMapNames(%q) = %q, %v, want %q", tc.rel, got, err, tc.want)
			}
		})
	}
}
