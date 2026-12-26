// @ts-check
import { parse } from "./typed.js";

/** @returns {import("preact").JSX.Element} */
export function Parsed() {
	return <p>{parse(10)}</p>;
}
