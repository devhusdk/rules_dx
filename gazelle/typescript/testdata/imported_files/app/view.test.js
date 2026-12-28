import { expect, test } from "vitest";
import "../styles/shared.css";
import "./parts/part.css";
import { view } from "./view.js";

test("view", () => {
	expect(view).toMatchSnapshot();
});
