import { loadTypeScript, serve } from "./tsc_serve.mjs";

const ts = loadTypeScript(import.meta.url);

await serve((args) => {
	let status = 0;
	ts.executeCommandLine(
		{
			...ts.sys,
			exit: (code) => {
				status = code;
			},
		},
		() => undefined,
		args,
	);
	return status;
});
