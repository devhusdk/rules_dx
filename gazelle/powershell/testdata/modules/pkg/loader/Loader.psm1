$public = Get-ChildItem -Path (Join-Path $PSScriptRoot 'Public') -Filter '*.ps1' -Recurse
$private = Get-ChildItem "$PSScriptRoot/Private/*.ps1"
foreach ($file in @($public) + @($private)) {
    . $file.FullName
}

Export-ModuleMember -Function 'Get-Loaded'
