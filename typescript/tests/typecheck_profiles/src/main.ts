export function main(): number {
	const unused = 1;
	return 2;
}

export function first(values: number[]): number {
	return values[0].valueOf();
}

export function sign(value: number): number | undefined {
	if (value > 0) {
		return 1;
	}
}

export class Base {
	greet(): string {
		return "base";
	}
}

export class Child extends Base {
	greet(): string {
		return "child";
	}
}
