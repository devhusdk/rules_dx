/* Package govet is a govet fixture. */
package govet

import "fmt"

func Greet(name string) string {
	return fmt.Sprintf("hello %s", name)
}
