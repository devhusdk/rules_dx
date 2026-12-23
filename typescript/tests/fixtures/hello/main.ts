// Seed TypeScript entry; execution reuses the JavaScript binary wrapper
// over the compiled output (see //typescript:defs.bzl). The `.js`
// specifier is the TypeScript ESM idiom: it resolves to `./hello.ts` at
// typecheck and to the compiled `./hello.js` at node runtime. The tsconfig
// forces ESM emit (`module: ESNext`) because the runfiles tree carries the
// root `"type": "module"` package.json.
import { hello } from "./hello.js";

declare const process: { stdout: { write: (text: string) => void } };

process.stdout.write(`${hello("world")}\n`);
