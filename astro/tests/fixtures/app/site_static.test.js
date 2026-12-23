import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const site = path.join(path.dirname(fileURLToPath(import.meta.url)), "site");
const html = fs.readFileSync(path.join(site, "index.html"), "utf8");

describe("astro_build site", () => {
	test("renders the static components", () => {
		expect(html).toMatch(/<h1[^>]*>Hello from Astro<\/h1>/);
		expect(html).toMatch(/<h2>Counter<\/h2>/);
		expect(html).toMatch(/\.site-header\[data-astro-cid-[a-z0-9]+\]/);
	});

	test("renders the components of another package", () => {
		expect(html).toMatch(/<p class="badge"[^>]*>Linked package<\/p>/);
		expect(html).toMatch(/<p class="notice"[^>]*>Relative import<\/p>/);
	});

	test("compiles a linked package without the tsconfig.json of the app", () => {
		expect(html).toMatch(/<p class="badge"[^>]*>Typed package<\/p>/);
	});

	test("defines the declared class fields of a linked package", () => {
		expect(html).toMatch(/<p[^>]* id="fields"[^>]*>label<\/p>/);
	});

	test("keeps the side effects of files outside the app", () => {
		expect(html).toMatch(/<p[^>]* id="locales"[^>]*>en-GB<\/p>/);
	});

	test("generates the Tailwind classes of the app only", () => {
		expect(html).toMatch(/text-transform:\s*uppercase/);
		expect(html).not.toMatch(/text-decoration-line:/);
	});

	test("emits a hashed image that exists in the tree", () => {
		const match = /src="\/(_astro\/logo\.[\w-]+\.png)"/.exec(html);
		expect(match).not.toBeNull();
		expect(fs.existsSync(path.join(site, match[1]))).toBe(true);
	});

	test("emits a client:load island with its chunks", () => {
		const island = /<astro-island [^>]*>/.exec(html);
		expect(island).not.toBeNull();
		expect(island[0]).toContain('client="load"');
		for (const attr of ["component-url", "renderer-url"]) {
			const url = new RegExp(`${attr}="/([^"]+)"`).exec(island[0]);
			expect(url).not.toBeNull();
			expect(fs.existsSync(path.join(site, url[1]))).toBe(true);
		}
	});

	test("copies public files", () => {
		expect(fs.readFileSync(path.join(site, "robots.txt"), "utf8")).toContain(
			"User-agent: *",
		);
	});
});
