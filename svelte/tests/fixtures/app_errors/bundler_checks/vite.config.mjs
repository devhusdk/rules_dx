import { defineConfig } from "vite";

const bundler = { rolldownOptions: { checks: { circularDependency: true } } };

export default defineConfig({
	build: bundler,
	plugins: [
		{
			name: "record-checks",
			generateBundle() {
				const { build, worker } = this.environment.getTopLevelConfig();
				this.emitFile({
					fileName: "checks.json",
					source: JSON.stringify({
						build: build.rolldownOptions.checks,
						worker: worker.rolldownOptions.checks,
					}),
					type: "asset",
				});
			},
		},
	],
	worker: bundler,
});
