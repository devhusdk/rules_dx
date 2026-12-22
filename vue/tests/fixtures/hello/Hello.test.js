import { createSSRApp } from "vue";
import { renderToString } from "vue/server-renderer";
import Hello from "./HelloGreeting.vue";
import Options from "./OptionsGreeting.vue";
import Static from "./StaticGreeting.vue";
import Typed from "./TypedGreeting.vue";

describe("HelloGreeting.vue", () => {
	test("renders the greeting built by the local helper", async () => {
		const html = await renderToString(createSSRApp(Hello));
		expect(html).toContain("hello world");
	});
});

describe("OptionsGreeting.vue", () => {
	test("renders the template of a typed plain script component", async () => {
		const html = await renderToString(createSSRApp(Options));
		expect(html).toContain("hello options");
	});
});

describe("StaticGreeting.vue", () => {
	test("renders a component without a script", async () => {
		const html = await renderToString(createSSRApp(Static));
		expect(html).toContain("hello template");
	});
});

describe("TypedGreeting.vue", () => {
	test("renders a script setup component with typed props", async () => {
		const html = await renderToString(createSSRApp(Typed, { name: "typed" }));
		expect(html).toContain("hello typed");
	});
});
