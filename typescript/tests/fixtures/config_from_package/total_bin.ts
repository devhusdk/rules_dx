import { total } from "./total.ts";

if (total([1, 2]) !== "Hello: 3") {
	throw new Error(total([1, 2]));
}
