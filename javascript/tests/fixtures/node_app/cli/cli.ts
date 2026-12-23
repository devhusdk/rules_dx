import {
	type Bump,
	type Entry,
	findEntry,
	latestStable,
	nextVersion,
	parseRegistry,
	RegistryError,
	satisfying,
	schema,
} from "@node-app/registry";

export interface Io {
	out: (line: string) => void;
	err: (line: string) => void;
	read: (path: string) => string;
	resolve: (path: string) => string;
}

export const USAGE =
	"usage: registry [--file PATH] list | latest NAME | next NAME major|minor|patch | satisfy NAME RANGE | schema | where";

const UNREADABLE = 3;
const NOT_FOUND = 4;

const BUMPS: readonly string[] = ["major", "minor", "patch"];

const ARITY: ReadonlyMap<string | undefined, number> = new Map([
	["list", 0],
	["latest", 1],
	["next", 2],
	["satisfy", 2],
]);

function lookup(entries: Entry[], name: string | undefined): Entry | number {
	const entry = name === undefined ? undefined : findEntry(entries, name);
	return entry ?? NOT_FOUND;
}

export function run(
	argv: string[],
	io: Io,
	defaultFile: string,
	envFile: string | undefined,
): number {
	const args = [...argv];
	let file = envFile ?? defaultFile;
	if (args[0] === "--file") {
		const [, given] = args;
		if (given === undefined) {
			io.err(USAGE);
			return 2;
		}
		file = given;
		args.splice(0, 2);
	}
	const command = args.shift();
	if (command === "schema") {
		io.out(`schema ${schema()}`);
		return 0;
	}
	if (args.length !== ARITY.get(command)) {
		io.err(USAGE);
		return 2;
	}
	if (command === "next" && !BUMPS.includes(args[1] ?? "")) {
		io.err(USAGE);
		return 2;
	}
	let entries: Entry[];
	try {
		entries = parseRegistry(io.read(io.resolve(file)));
	} catch (error) {
		if (error instanceof RegistryError) {
			io.err(`registry: ${error.message}`);
		} else {
			io.err("registry: cannot read registry file");
		}
		return UNREADABLE;
	}
	if (command === "list") {
		for (const entry of entries) {
			io.out(`${entry.name} ${latestStable(entry) ?? "none"}`);
		}
		return 0;
	}
	const entry = lookup(entries, args[0]);
	if (typeof entry === "number") {
		io.err(`registry: no package ${args[0]}`);
		return entry;
	}
	try {
		if (command === "latest") {
			const version = latestStable(entry);
			if (version === undefined) {
				io.err(`registry: package ${entry.name} has no stable release`);
				return NOT_FOUND;
			}
			io.out(version);
		} else if (command === "next") {
			io.out(nextVersion(entry, args[1] as Bump));
		} else {
			const range = args[1] as string;
			const version = satisfying(entry, range);
			if (version === undefined) {
				io.err(`registry: no version of ${entry.name} satisfies ${range}`);
				return NOT_FOUND;
			}
			io.out(version);
		}
	} catch (error) {
		if (error instanceof RegistryError) {
			io.err(`registry: ${error.message}`);
			return error.code === "bad_range" ? 2 : NOT_FOUND;
		}
		throw error;
	}
	return 0;
}
