import { expect, test } from "vitest";
import { styles } from "./main.js";

test("styles", () => {
	expect(styles).toMatchSnapshot();
});
