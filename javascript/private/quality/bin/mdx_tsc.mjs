import { createRequire } from "node:module";
import { compile } from "@mdx-js/mdx";
import { createMdxLanguagePlugin } from "@mdx-js/language-service";
import remarkFrontmatter from "remark-frontmatter";
import remarkGfm from "remark-gfm";
import { reportParseErrors } from "./tsc_common.mjs";

const require = createRequire(import.meta.url);
const { runTsc } = require("@volar/typescript/lib/quickstart/runTsc");

await reportParseErrors("mdx", async (path, value) => {
  try {
    await compile({ path, value }, { remarkPlugins: [remarkFrontmatter, remarkGfm] });
    return [];
  } catch (error) {
    return [
      {
        line: error.line ?? 1,
        column: error.column ?? 1,
        rule: error.ruleId ?? error.source ?? "compile",
        message: String(error.reason ?? error.message),
      },
    ];
  }
});

runTsc(require.resolve("typescript/lib/tsc"), [".mdx"], () => [
  createMdxLanguagePlugin([remarkFrontmatter, remarkGfm], [], true),
]);
