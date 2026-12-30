import { expect, test } from "vitest";

test("renders and draws with WebGL in WebKit", () => {
	document.body.innerHTML = "<p>hello</p>";
	const canvas = document.createElement("canvas");

	expect(document.querySelector("p").offsetHeight).toBeGreaterThan(0);
	expect(canvas.getContext("webgl")).not.toBeNull();
	expect(navigator.userAgent).toContain("Version/");
});
