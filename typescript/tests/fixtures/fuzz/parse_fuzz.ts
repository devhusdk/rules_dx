export function fuzz(data: Uint8Array): void {
	if (String.fromCharCode(...data.subarray(0, 2)) === "FU") {
		throw new Error("found FU");
	}
}
