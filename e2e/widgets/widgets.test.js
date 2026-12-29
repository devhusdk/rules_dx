import { badge } from "./widgets.js";

it("badges a name", () => {
	expect(badge("poly")).toBe("[poly]");
});
