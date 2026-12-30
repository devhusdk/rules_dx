import { expect, test } from "vitest";

test("runs in a real browser", () => {
	document.body.innerHTML = "<p>hello</p>";

	expect(document.querySelector("p").offsetHeight).toBeGreaterThan(0);
	expect(navigator.userAgent).toContain("Chrome");
});
