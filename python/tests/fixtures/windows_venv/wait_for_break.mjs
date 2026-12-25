import { spawnSync } from "node:child_process";

const CLEANUP = "process.stdout.write('cleaned up')";
const IDLE_MILLISECONDS = 1000;

process.on("SIGBREAK", () => {
	spawnSync(process.env.JS_BINARY__NODE_BINARY, ["-e", CLEANUP], {
		stdio: "inherit",
	});
	process.exit(Number(process.argv.at(-1)));
});
setInterval(process.uptime, IDLE_MILLISECONDS);
process.stdout.write("ready\n");
