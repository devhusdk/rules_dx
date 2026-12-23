# Split binary layout

The library package stays fully generated while the thin `cc_binary` lives
in the excluded `main/` child directory, so generation never rewrites
handwritten binary ownership.
