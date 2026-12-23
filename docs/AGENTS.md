# Documentation Instructions

- Docs are for people who use or release rules_dx: command pages, guides, tutorials, READMEs, `examples/`, and runbooks like `RELEASING.md`. The docs build generates doc pages such as the support matrix, the supported surface, the quality configs, the Bazel preset (`docs/bazel-preset.md`), the command flags (`docs/command-flags.md`) and the language pages. Never commit them.
- One page per command or task. Commands first. Short sentences.
- Write for a person who just arrived: start each page with one line on what it helps them do, then the steps. Use "you". Show a working example before the reference tables. Prefer everyday words over jargon, and explain a Bazel term the first time a page uses it.
- User docs stay complete: every command page documents its flags, scopes, output, reports, exit codes, and examples. Match `dx <command> --help`.
- Delete rationale, history, alternatives, status notes, qualification notes, and issue numbers. If a user does not type it or decide it, delete it. The exception is the "What rules_dx replaces" section in `README.md`.
- Never add `See:`/`Contract:` chains or links to deleted pages. Fix old links by deleting the sentence, not by repointing it.
- Never hand-copy counts or lists that code or a generated page already holds. Generate them or leave them out.
- `docs/design/` is the exception: it holds design records that fix decisions for maintainers. Write rules, not history, one section per decision, and keep each page under 1300 words. Don't restate a rule a schema or check already enforces. These pages stay out of the user book.
