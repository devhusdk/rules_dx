import { spawn, spawnSync } from "node:child_process";
import path from "node:path";

const binary = path.join(
	process.env.JS_BINARY__RUNFILES,
	process.env.JS_BINARY__WORKSPACE,
	process.env.SITE,
);

const MILLISECONDS_PER_SECOND = 1000;

function serve() {
	const server = spawn(binary, ["-p", "0"], {
		shell: process.platform === "win32",
		detached: process.platform !== "win32",
	});
	const url = new Promise((resolve, reject) => {
		let said = "";
		const read = (chunk) => {
			said += chunk;
			const found = /http:\/\/localhost:(\d+)/.exec(said);
			if (found && said.includes("Ready")) {
				resolve(found[0]);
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

test(
	"serves the built page and the public files",
	async () => {
		const server = serve();
		try {
			const url = await server.url;
			const page = await fetch(url);
			expect(page.ok).toBe(true);
			expect(await page.text()).toContain("<h1>Hello from Next</h1>");
			const file = await fetch(`${url}/hello.txt`);
			expect(await file.text()).toBe("public file\n");
		} finally {
			server.stop();
		}
	},
	Number(process.env.TEST_TIMEOUT) * MILLISECONDS_PER_SECOND,
);
