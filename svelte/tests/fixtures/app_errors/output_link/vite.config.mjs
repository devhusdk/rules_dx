import fs from "node:fs";
import path from "node:path";
import { defineConfig } from "vite";

let outDir;

export default defineConfig({
	plugins: [
		{
			name: "output-link",
			configResolved: ({ root, build }) => {
				outDir = path.resolve(root, build.outDir);
			},
			closeBundle: () => {
				const dir = path.join(outDir, "d");
				fs.mkdirSync(dir);
				fs.writeFileSync(path.join(dir, "f"), "linked");
				fs.symlinkSync("f", path.join(dir, "rel"), "file");
			},
		},
	],
});
