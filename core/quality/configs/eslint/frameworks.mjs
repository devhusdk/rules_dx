import astro, { strict as astroStrict } from "./frameworks/astro.mjs";
import mdx, { strict as mdxStrict } from "./frameworks/mdx.mjs";
import react, { strict as reactStrict } from "./frameworks/react.mjs";
import svelte, { strict as svelteStrict } from "./frameworks/svelte.mjs";
import vue, { strict as vueStrict } from "./frameworks/vue.mjs";

export default [...astro, ...mdx, ...react, ...svelte, ...vue];
export const strict = [
	...astroStrict,
	...mdxStrict,
	...reactStrict,
	...svelteStrict,
	...vueStrict,
];
