import { defineConfig, envField } from "astro/config";

export default defineConfig({
	env: {
		schema: {
			PUBLIC_SITE_NAME: envField.string({
				context: "client",
				access: "public",
				default: "dx",
			}),
		},
	},
});
