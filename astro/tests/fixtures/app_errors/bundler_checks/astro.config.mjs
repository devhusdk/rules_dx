import { defineConfig } from "astro/config";

export default defineConfig({
	vite: {
		plugins: [
			{
				apply: "build",
				buildStart() {
					const { build, worker } = this.environment.getTopLevelConfig();
					const timings = [build, worker].map(
						({ rolldownOptions }) => rolldownOptions.checks?.bundlerTimings,
					);
					throw new Error(`timings ${timings.join(" and ")}`);
				},
				name: "record-checks",
			},
		],
	},
});
