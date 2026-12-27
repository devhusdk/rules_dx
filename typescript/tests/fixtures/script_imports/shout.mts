import { greeting } from "./greeting.mjs";

export function shout(name: string): string {
	return greeting(name).toUpperCase();
}
