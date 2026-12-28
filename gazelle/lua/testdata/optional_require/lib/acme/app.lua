local ok, sip = pcall(require, "acme.sip")

if not ok then
   sip = require("sip")
end

return { sip = sip, fast = pcall(require, "acme.accelerator") }
