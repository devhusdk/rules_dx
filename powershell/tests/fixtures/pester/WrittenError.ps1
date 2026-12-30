[CmdletBinding()]
param()

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$ErrorActionPreference = 'Continue'

$PSCmdlet.WriteError([System.Management.Automation.ErrorRecord]::new('a written error', 'WrittenError', 'NotSpecified', $null))
