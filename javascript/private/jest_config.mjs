import path from "node:path";
import { pathToFileURL } from "node:url";

const {
	JS_BINARY__RUNFILES,
	JS_BINARY__WORKSPACE,
	TEST_SHARD_INDEX,
	TEST_TOTAL_SHARDS,
	TESTBRIDGE_TEST_ONLY,
} = process.env;
const DISCOVERY = ["preset", "projects", "testMatch", "testRegex"];
const DISCOVERY_ARGUMENT = /^--(?:preset|projects|testMatch|testRegex)(?:=|$)/;
const TEST_MATCH = [
	"**/__tests__/**/*.?([mc])[jt]s?(x)",
	"**/?(*.)+(spec|test).?([mc])[jt]s?(x)",
	"**/*_test.?([mc])[jt]s?(x)",
];

const settings = JSON.parse("{{SETTINGS}}");

function runfile(shortPath) {
	return path.join(JS_BINARY__RUNFILES, JS_BINARY__WORKSPACE, shortPath);
}

async function projectConfig() {
	if (!settings.config) {
		return {};
	}
	const json = path.extname(settings.config).toLowerCase() === ".json";
	const { default: exported } = await import(
		pathToFileURL(runfile(settings.config)).href,
		json ? { with: { type: "json" } } : undefined
	);
	return typeof exported === "function" ? await exported() : exported;
}

function choosesTests(config) {
	return (
		DISCOVERY.some((key) => config[key] !== undefined) ||
		process.argv.some((argument) => DISCOVERY_ARGUMENT.test(argument))
	);
}

function discovery(config) {
	if (TESTBRIDGE_TEST_ONLY) {
		return { testMatch: undefined };
	}
	return choosesTests(config) ? {} : { testMatch: TEST_MATCH };
}

function emptyShard() {
	const lastShard = Number(TEST_TOTAL_SHARDS) - 1;
	return Number(TEST_SHARD_INDEX) < lastShard ? { passWithNoTests: true } : {};
}

export default async function jestConfig() {
	const config = await projectConfig();
	return {
		...config,
		...discovery(config),
		...emptyShard(),
		reporters: [
			...(config.reporters ?? ["default"]),
			runfile(settings.reporter),
		],
		rootDir: path.resolve(runfile(settings.rootDir), config.rootDir ?? ""),
	};
}
