const { Deno } = globalThis;
const HEX = 16;
const [manifestPath, ...rest] = Deno.args;

function dirname(path) {
	return path.slice(0, path.lastIndexOf("/")) || ".";
}

async function exists(path) {
	try {
		await Deno.stat(path);
		return true;
	} catch (error) {
		if (error instanceof Deno.errors.NotFound) {
			return false;
		}
		throw error;
	}
}

async function runfilesManifest() {
	const file = Deno.env.get("RUNFILES_MANIFEST_FILE");
	if (!file) {
		return new Map();
	}
	const lines = (await Deno.readTextFile(file))
		.split("\n")
		.filter((line) => line.includes(" "));
	return new Map(
		lines.map((line) => [
			line.slice(0, line.indexOf(" ")),
			line.slice(line.indexOf(" ") + 1),
		]),
	);
}

const listed = await runfilesManifest();

async function locate(path) {
	const root = Deno.env.get("RUNFILES_DIR");
	if (root && (await exists(`${root}/${path}`))) {
		return `${root}/${path}`;
	}
	return listed.get(path) ?? path;
}

async function place(from, to) {
	await Deno.mkdir(dirname(to), { recursive: true });
	await Deno.copyFile(from, to);
}

async function sha256(text) {
	const digest = await crypto.subtle.digest(
		"SHA-256",
		new TextEncoder().encode(text),
	);
	return Array.from(new Uint8Array(digest), (byte) =>
		byte.toString(HEX).padStart(2, "0"),
	).join("");
}

async function cacheModule(cache, entry, content) {
	const url = new URL(entry.url);
	const scheme = url.protocol.slice(0, -1);
	const host = url.port ? `${url.hostname}_PORT${url.port}` : url.hostname;
	const file = `${cache}/remote/${scheme}/${host}/${await sha256(url.pathname + url.search)}`;
	const metadata = JSON.stringify({
		headers: entry.headers,
		url: entry.url,
		time: 0,
	});
	const trailer = new TextEncoder().encode(
		`\n// denoCacheMetadata=${metadata}`,
	);
	const bytes = new Uint8Array(content.length + trailer.length);
	bytes.set(content);
	bytes.set(trailer, content.length);
	await Deno.mkdir(dirname(file), { recursive: true });
	await Deno.writeFile(file, bytes);
}

async function fillCache(cache, { index, files }) {
	const entries = JSON.parse(await Deno.readTextFile(await locate(index)));
	await Promise.all(
		entries.map(async (entry) =>
			cacheModule(
				cache,
				entry,
				await Deno.readFile(await locate(files[entry.file])),
			),
		),
	);
}

const manifest = JSON.parse(await Deno.readTextFile(manifestPath));
const testing = manifest.mode === "test";
const work = testing
	? `${Deno.env.get("TEST_TMPDIR")}/dx_deno`
	: await Deno.makeTempDir();
const workspace = `${work}/workspace`;
const denoDir = `${work}/dir`;
await Deno.mkdir(workspace, { recursive: true });
await Promise.all(
	manifest.files.map(async (file) =>
		place(await locate(file.from), `${workspace}/${file.to}`),
	),
);
await Promise.all(manifest.indexes.map((entry) => fillCache(denoDir, entry)));

async function runDeno(command) {
	const { code } = await new Deno.Command(Deno.execPath(), {
		args: command,
		cwd: workspace,
		env: { DENO_DIR: denoDir, DENO_NO_UPDATE_CHECK: "1" },
	}).spawn().status;
	return code;
}

async function writeLcov(output) {
	const root = `${(await Deno.realPath(workspace)).replaceAll("\\", "/")}/`;
	const report = `${work}/coverage.lcov`;
	const code = await runDeno([
		"coverage",
		"--lcov",
		`--output=${report}`,
		`${work}/coverage`,
	]);
	if (code !== 0) {
		return code;
	}
	const lcov = await Deno.readTextFile(report);
	await Deno.writeTextFile(
		output,
		lcov.replace(
			/^SF:(.*)$/gm,
			(_, path) => `SF:${path.replaceAll("\\", "/").replace(root, "")}`,
		),
	);
	return 0;
}

function lockFlags() {
	const config = manifest.config
		? ["--config", manifest.config]
		: ["--no-config"];
	const lock = manifest.lock
		? ["--lock", manifest.lock, "--frozen"]
		: ["--no-lock"];
	return ["--cached-only", ...config, ...lock];
}

function testFlags() {
	const filter = Deno.env.get("TESTBRIDGE_TEST_ONLY");
	const xml = Deno.env.get("XML_OUTPUT_FILE");
	return [
		...(filter ? ["--filter", filter] : []),
		...(xml ? ["--junit-path", xml] : []),
		...rest,
	];
}

const coverage = testing ? Deno.env.get("COVERAGE_DIR") : undefined;
const args = [
	testing ? "test" : "check",
	...lockFlags(),
	...(testing ? testFlags() : []),
	...(coverage ? [`--coverage=${work}/coverage`] : []),
	...manifest.check,
];

let status = await runDeno(args);
if (status === 0 && coverage) {
	status = await writeLcov(`${coverage}/deno.dat`);
}
if (!testing) {
	await Deno.remove(work, { recursive: true });
	if (status === 0) {
		await Deno.writeTextFile(rest[0], "");
	}
}
Deno.exit(status);
