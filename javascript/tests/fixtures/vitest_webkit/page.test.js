import { expect, test } from "vitest";

import { show } from "./page.js";

test("renders and draws with WebGL in WebKit", () => {
	document.body.innerHTML = "<p>hello</p>";
	const canvas = document.createElement("canvas");

	expect(show("hello")).toBeGreaterThan(0);
	expect(canvas.getContext("webgl")).not.toBeNull();
	expect(navigator.userAgent).toContain("Version/");
});
