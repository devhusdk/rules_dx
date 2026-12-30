import { expect, test } from "vitest";
import { server } from "vitest/browser";

const AGENTS = { chromium: "Chrome", firefox: "Firefox", webkit: "Version/" };

test("runs in the browser of its project", () => {
	document.body.innerHTML = "<p>hello</p>";

	expect(document.querySelector("p").offsetHeight).toBeGreaterThan(0);
	expect(navigator.userAgent).toContain(AGENTS[server.browser]);
});
