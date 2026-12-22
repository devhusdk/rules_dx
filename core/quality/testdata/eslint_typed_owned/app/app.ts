import clsx from "clsx";
import { load, makeRow } from "../dep/dep";

export function rowId(): number {
	load();
	return makeRow(1).id;
}

export function label(): string {
	return clsx("a") as string;
}

export type { Row } from "../dep/dep";
