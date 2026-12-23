/* Package ignored is a staticcheck fixture. */
package ignored

func Size(text string) int {
	//lint:ignore SA4006 the fixture shows that a reason silences the finding
	n := len(text)
	n = 2 * len(text)
	return n
}
