/* Package errcheck is an errcheck fixture. */
package errcheck

import "os"

func Remove(path string) {
	_ = os.Remove(path)
}
