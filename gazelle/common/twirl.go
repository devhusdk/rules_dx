package common

const twirlInfix = ".scala."

var TwirlFormats = []string{"html", "txt", "xml", "js"}

var TwirlExts = func() []string {
	exts := make([]string, 0, len(TwirlFormats))
	for _, format := range TwirlFormats {
		exts = append(exts, twirlInfix+format)
	}
	return exts
}()

func IsTwirlTemplate(name string) bool { return HasExt(name, TwirlExts) }
