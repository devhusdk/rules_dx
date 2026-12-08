const builtin = "node:fs";
const fs = await import(builtin);

fs.writeFileSync("mdx_side_effect.marker", "ran");
