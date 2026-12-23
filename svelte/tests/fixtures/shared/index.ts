export function describeChange(value: number): string {
	return value === 0 ? "No changes yet" : `Changed to ${value}`;
}
