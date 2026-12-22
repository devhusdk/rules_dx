/* Package unexplained is a staticcheck fixture. */
package unexplained

func Size(text string) int {
	//lint:ignore SA4006
	n := len(text)
	n = 2 * len(text)
	return n
}
