import fs from "node:fs";
import path from "node:path";
import { setTimeout } from "node:timers/promises";
import { defineConfig } from "vite";

const POLL_MS = 20;
const BUILDS = 2;
const { MEETING_DIR } = process.env;

async function allHere() {
	if (fs.readdirSync(MEETING_DIR).length < BUILDS) {
		await setTimeout(POLL_MS);
		await allHere();
	}
}

async function meet() {
	fs.writeFileSync(path.join(MEETING_DIR, String(process.pid)), "");
	await allHere();
}

export default defineConfig({
	plugins: [{ name: "meeting", buildStart: meet }],
});
