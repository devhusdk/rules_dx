@{
    RootModule        = 'DataMod.psm1'
    ModuleVersion     = '1.0.0'
    GUID              = '8c0d3e57-6f0b-4c55-9a36-2f7e4b1d9a60'
    TypesToProcess    = @('DataMod.types.ps1xml')
    FunctionsToExport = @('Get-DataGreeting')
}
