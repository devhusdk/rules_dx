import { spawn, spawnSync } from "node:child_process";
import fs from "node:fs";
import net from "node:net";
import path from "node:path";

const binary = path.join(
	process.env.JS_BINARY__RUNFILES,
	process.env.JS_BINARY__WORKSPACE,
	process.env.SITE,
);

async function freePort() {
	const probe = net.createServer();
	await new Promise((resolve) => probe.listen(0, "127.0.0.1", resolve));
	const { port } = probe.address();
	await new Promise((resolve) => probe.close(resolve));
	return port;
}

async function serve() {
	const port = await freePort();
	const server = spawn(binary, [], {
		env: { ...process.env, HOST: "127.0.0.1", PORT: String(port) },
		shell: process.platform === "win32",
		detached: process.platform !== "win32",
	});
	const url = new Promise((resolve, reject) => {
		let said = "";
		const read = (chunk) => {
			said += chunk;
			if (said.includes("Listening on")) {
				resolve(`http://127.0.0.1:${port}`);
			}
		};
		server.stdout.on("data", read);
		server.stderr.on("data", read);
		server.on("exit", (code) => reject(new Error(`exit ${code}: ${said}`)));
	});
	const stop = () => {
		if (server.exitCode !== null) {
			return;
		}
		if (process.platform === "win32") {
			spawnSync("taskkill", ["/pid", String(server.pid), "/t", "/f"]);
		} else {
			process.kill(-server.pid);
		}
	};
	return { url, stop };
}

test("serves the rendered page, the server route and the public files", async () => {
	const server = await serve();
	try {
		const url = await server.url;
		const page = await fetch(url);
		expect(page.ok).toBe(true);
		expect(await page.text()).toContain("<p>1.0</p>");
		const api = await fetch(`${url}/api/hello`);
		expect(await api.json()).toEqual({ ok: true, text: "hello" });
		const file = await fetch(`${url}/hello.txt`);
		expect(await file.text()).toBe("public file\n");
	} finally {
		server.stop();
	}
});

test("names no directory of the build host in its source maps", () => {
	const output = path.join(path.dirname(binary), "..", ".output");
	const maps = fs
		.readdirSync(output, { recursive: true })
		.filter((file) => file.endsWith(".map"));
	const leaked = maps
		.flatMap(
			(file) => JSON.parse(fs.readFileSync(path.join(output, file))).sources,
		)
		.filter(
			(source) => path.isAbsolute(source) || source.includes("bazel-out"),
		);
	expect(maps).not.toEqual([]);
	expect(leaked).toEqual([]);
});
