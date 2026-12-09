/* Package clean is a gotype fixture. */
package clean

import (
	"fmt"
	"rules_dx/go/tests/fixtures/gotype/base"
	"strings"
)

func Greeting() string {
	return strings.ToUpper(fmt.Sprintf("hello %s", base.Name))
}
