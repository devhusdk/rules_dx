import { word } from "./word.ts";

export function total(numbers: number[]) {
	return `${word}: ${numbers.reduce((sum, n) => sum + n, 0)}`;
}
