import preact from "@astrojs/preact";
import tailwindcss from "@tailwindcss/vite";
import { defineConfig, passthroughImageService } from "astro/config";

export default defineConfig({
	image: { service: passthroughImageService() },
	integrations: [preact()],
	vite: { build: { sourcemap: true }, plugins: [tailwindcss()] },
});
