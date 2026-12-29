using System;
using System.IO;

var root = Path.Combine(AppContext.BaseDirectory, "wwwroot");
var bundle = File.ReadAllText(Path.Combine(root, "Styles.styles.css"));
var shipped = File.Exists(Path.Combine(root, "_content", "Badges", "Badges.bundle.scp.css"));
return bundle.Contains("_content/Badges/Badges.bundle.scp.css", StringComparison.Ordinal) && shipped
    ? 0
    : 1;
