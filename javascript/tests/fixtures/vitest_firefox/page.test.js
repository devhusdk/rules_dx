import { expect, test } from "vitest";
import { server } from "vitest/browser";

import { show } from "./page.js";

test("runs in the browser of its project", () => {
	expect(show("hello")).toBeGreaterThan(0);
	expect(navigator.userAgent).toContain(
		server.browser === "firefox" ? "Firefox" : "Chrome",
	);
});
