# Go merge and cleanup

Verifies generated attribute refresh, user-owned attribute preservation,
conservative stale-rule cleanup, and `embedsrcs` from `//go:embed` per
`gazelle/go/lang.go`.

`embed_kept` keeps a `# keep` entry when no pattern matches a file. `embed_outputs`
keeps the name of a rule and a file whose rule declares no output, and drops an
unused file. `embed_select` keeps a label and a rule name beside a `select()`, drops a
missing file and adds an embedded one.
