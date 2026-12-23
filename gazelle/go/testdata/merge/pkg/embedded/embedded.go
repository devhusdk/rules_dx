package embedded

import "embed"

//go:embed banner.txt data.txt version.txt
//go:embed "static"
var Files embed.FS
