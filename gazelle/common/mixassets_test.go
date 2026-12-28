package common

import "testing"

func TestMixGivesAsset(t *testing.T) {
	const lock = `{"ecosystem": "hex", "packages": [
		{"name": "phoenix", "provides": ["Phoenix", "app:phoenix"]},
		{"name": "phoenix_live_view", "provides": ["Phoenix.LiveView", "app:phoenix_live_view"]},
		{"name": "tailwind", "provides": ["Tailwind", "app:tailwind"]}
	]}`
	const noAssets = `{"ecosystem": "hex", "packages": [{"name": "jason", "provides": ["Jason", "app:jason"]}]}`
	for _, tc := range []struct {
		name, lock, mix, rel, spec string
		want                       bool
	}{
		{"locked package", lock, "mix.exs", "assets/js", "phoenix", true},
		{"file of a locked package", lock, "mix.exs", "assets/js", "phoenix/priv/static/phoenix.mjs", true},
		{"hooks of the app", lock, "mix.exs", "assets/js", "phoenix-colocated/shop", true},
		{"plugin of the Tailwind program", lock, "mix.exs", "assets/vendor", "tailwindcss/plugin", true},
		{"app of an umbrella", lock, "apps/web/mix.exs", "apps/web/assets/js", "phoenix", true},
		{"package not in the lock", lock, "mix.exs", "assets/js", "chart.js", false},
		{"Elixir module name", lock, "mix.exs", "assets/js", "Phoenix", false},
		{"folder outside the Mix project", lock, "web/mix.exs", "admin/js", "phoenix", false},
		{"hooks without LiveView", noAssets, "mix.exs", "assets/js", "phoenix-colocated/shop", false},
		{"plugin without Tailwind", noAssets, "mix.exs", "assets/vendor", "tailwindcss/plugin", false},
	} {
		t.Run(tc.name, func(t *testing.T) {
			c := buildCodeRepo(t, map[string]string{LockName("hex"): tc.lock, tc.mix: ""})
			if errs := ConfigureExternal(c, "", nil); errs != nil {
				t.Fatal(errs)
			}
			if got := MixGivesAsset(c, tc.rel, tc.spec); got != tc.want {
				t.Errorf("MixGivesAsset(%q, %q) = %v, want %v", tc.rel, tc.spec, got, tc.want)
			}
		})
	}
}
