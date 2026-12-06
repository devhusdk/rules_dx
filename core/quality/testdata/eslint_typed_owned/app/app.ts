import { load, makeRow } from "../dep/dep";

export function rowId(): number {
	load();
	return makeRow(1).id;
}

export type { Row } from "../dep/dep";
