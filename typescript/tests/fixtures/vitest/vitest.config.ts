import { defineConfig, type ViteUserConfig } from "vitest/config";

const config: ViteUserConfig = defineConfig({
	test: { include: ["**/*.test.ts"], setupFiles: ["./setup.ts"] },
});

export default config;
