using System;
using System.IO;

var root = Path.Combine(AppContext.BaseDirectory, "wwwroot");
var bundle = File.ReadAllText(Path.Combine(root, "Styles.styles.css"));
var shipped = File.Exists(Path.Combine(root, "_content", "Badges", "Badges.bundle.scp.css"));
var script = File.Exists(Path.Combine(root, "_framework", "blazor.web.js"));
return
    bundle.Contains("_content/Badges/Badges.bundle.scp.css", StringComparison.Ordinal)
    && shipped
    && script
    ? 0
    : 1;
