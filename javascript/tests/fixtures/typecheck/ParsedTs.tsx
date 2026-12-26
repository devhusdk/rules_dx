import type { JSX } from "preact";

import { parse } from "./typed.js";

export function Parsed(): JSX.Element {
	return <p>{parse(10)}</p>;
}
