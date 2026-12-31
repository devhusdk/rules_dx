const { Deno } = globalThis;
const HEX = 16;
const NOTHING_COVERED = "error: No covered files included in the report";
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

const BLOCK = 512;
const NAME_AT = 0;
const NAME_END = 100;
const MODE_AT = 100;
const MODE_END = 108;
const SIZE_AT = 124;
const SIZE_END = 136;
const TYPE_AT = 156;
const MAGIC_AT = 257;
const MAGIC_END = 263;
const PREFIX_AT = 345;
const PREFIX_END = 500;
const OCTAL = 8;
const EXECUTE_DIGIT = /[1357]/;
const PERMISSION_DIGITS = 3;
const EXECUTABLE = 0o755;
const BASE32 = "abcdefghijklmnopqrstuvwxyz234567";
const BASE32_CHUNK = /.{1,5}/g;
const BASE32_BITS = 5;
const BYTE_BITS = 8;

function field(bytes, start, end) {
	const part = bytes.subarray(start, end);
	const nul = part.indexOf(0);
	return new TextDecoder().decode(nul < 0 ? part : part.subarray(0, nul));
}

function paxPath(data) {
	return new TextDecoder().decode(data).match(/^\d+ path=(.*)$/m)?.[1];
}

function ustarName(header) {
	const name = field(header, NAME_AT, NAME_END);
	const ustar = field(header, MAGIC_AT, MAGIC_END) === "ustar";
	const prefix = ustar ? field(header, PREFIX_AT, PREFIX_END) : "";
	return prefix ? `${prefix}/${name}` : name;
}

function isExecutable(header) {
	const mode = field(header, MODE_AT, MODE_END).trim();
	return EXECUTE_DIGIT.test(mode.slice(-PERMISSION_DIGITS));
}

function* tarFiles(bytes) {
	let offset = 0;
	let longName;
	while (offset + BLOCK <= bytes.length && bytes[offset] !== 0) {
		const header = bytes.subarray(offset, offset + BLOCK);
		const length = field(header, SIZE_AT, SIZE_END).trim() || "0";
		const size = Number.parseInt(length, OCTAL);
		const data = bytes.subarray(offset + BLOCK, offset + BLOCK + size);
		const type = String.fromCharCode(header[TYPE_AT]);
		offset += BLOCK + Math.ceil(size / BLOCK) * BLOCK;
		if (type === "x") {
			longName = paxPath(data) ?? longName;
		} else if (type === "L") {
			longName = field(data, 0, data.length);
		} else {
			if (type === "0" || type === "\0") {
				const name = longName ?? ustarName(header);
				yield { name, executable: isExecutable(header), data };
			}
			longName = undefined;
		}
	}
}

async function unpack(archive, directory) {
	const stream = new Blob([await Deno.readFile(archive)])
		.stream()
		.pipeThrough(new DecompressionStream("gzip"));
	const bytes = new Uint8Array(await new Response(stream).arrayBuffer());
	for (const { name, executable, data } of tarFiles(bytes)) {
		const parts = name.split("/").slice(1);
		if (parts.length === 0 || parts.includes("..")) {
			throw new Error(`${archive}: unsafe path ${name}`);
		}
		const file = `${directory}/${parts.join("/")}`;
		Deno.mkdirSync(dirname(file), { recursive: true });
		Deno.writeFileSync(file, data);
		if (executable && Deno.build.os !== "windows") {
			Deno.chmodSync(file, EXECUTABLE);
		}
	}
}

function base32(text) {
	const bits = Array.from(new TextEncoder().encode(text), (byte) =>
		byte.toString(2).padStart(BYTE_BITS, "0"),
	).join("");
	return bits
		.match(BASE32_CHUNK)
		.map((chunk) => BASE32[Number.parseInt(chunk.padEnd(BASE32_BITS, "0"), 2)])
		.join("");
}

function packageDirectory(cache, name) {
	const directory = name === name.toLowerCase() ? name : `_${base32(name)}`;
	return `${cache}/npm/registry.npmjs.org/${directory}`;
}

async function cachePackages(cache, packages, files) {
	const registries = Map.groupBy(packages, (entry) => entry.name);
	await Promise.all(
		Array.from(registries, async ([name, entries]) => {
			const directory = packageDirectory(cache, name);
			const versions = Object.fromEntries(
				entries.map(({ version, url, integrity }) => [
					version,
					{ version, dist: { tarball: url, integrity } },
				]),
			);
			await Deno.mkdir(directory, { recursive: true });
			await Deno.writeTextFile(
				`${directory}/registry.json`,
				JSON.stringify({ name, "dist-tags": {}, versions }),
			);
			await Promise.all(
				entries
					.filter((entry) => entry.file)
					.map(async ({ version, file }) =>
						unpack(await locate(files[file]), `${directory}/${version}`),
					),
			);
		}),
	);
}

async function fillCache(cache, { index, files }) {
	const { modules, npm } = JSON.parse(
		await Deno.readTextFile(await locate(index)),
	);
	await cachePackages(cache, npm, files);
	await Promise.all(
		modules.map(async (entry) =>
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

async function reportCoverage(report) {
	const { code, stderr } = await new Deno.Command(Deno.execPath(), {
		args: ["coverage", "--lcov", `--output=${report}`, `${work}/coverage`],
		cwd: workspace,
		env: { DENO_DIR: denoDir, DENO_NO_UPDATE_CHECK: "1", NO_COLOR: "1" },
		stderr: "piped",
	})
		.spawn()
		.output();
	if (new TextDecoder().decode(stderr).trim() === NOTHING_COVERED) {
		await Deno.writeTextFile(report, "");
		return 0;
	}
	await Deno.stderr.write(stderr);
	return code;
}

async function writeLcov(output) {
	const root = `${(await Deno.realPath(workspace)).replaceAll("\\", "/")}/`;
	const report = `${work}/coverage.lcov`;
	const code = await reportCoverage(report);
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
