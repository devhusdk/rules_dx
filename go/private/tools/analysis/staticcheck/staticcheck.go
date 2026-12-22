/* Package staticcheck provides the staticcheck analyzer set. */
package staticcheck

import "rules_dx/go/private/tools/analysis/unit"

/* Tool runs the staticcheck analyzers its staticcheck.conf selects. */
var Tool = unit.Tool{Name: "staticcheck", Configure: configure, Analyzers: selected}
