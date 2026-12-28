rockspec_format = "3.0"
package = "acme"
version = "dev-1"
source = { url = "git+https://example.com/acme.git" }
build = {
   type = "builtin",
   modules = {
      ["acme.app"] = "lib/acme/app.lua",
      ["acme.sip"] = "lib/acme/sip.lua",
   },
}
