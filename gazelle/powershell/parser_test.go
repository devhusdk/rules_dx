package powershell

import (
	"strings"
	"testing"
)

type parseCase struct {
	name     string
	src      string
	manifest bool
	want     string
}

var parseCases = []parseCase{
	{"bare", "Import-Module Greet\n", false, "Greet"},
	{"lowercase command", "import-module greet -Force\n", false, "greet"},
	{"named", "Import-Module -Force -Name 'Greet'\n", false, "Greet"},
	{"named inline", "Import-Module -Name:Greet\n", false, "Greet"},
	{"list", "Import-Module A, 'B',\"C\"\n", false, "A,B,C"},
	{"value flags", "Import-Module Pester -MinimumVersion 5.7.1 -ErrorAction Stop\n", false, "Pester"},
	{"flag first", "Import-Module -MinimumVersion 5.7.1 Pester\n", false, "Pester"},
	{"join-path", "Import-Module (Join-Path $PSScriptRoot \"Greet.psm1\") -Force\n", false, "Greet"},
	{"join-path manifest", "Import-Module (Join-Path $PSScriptRoot 'lib' 'Greet.psd1')\n", false, "Greet"},
	{"interpolated path", "Import-Module \"$PSScriptRoot/Greet.psm1\"\n", false, "Greet"},
	{"bare path", "Import-Module $PSScriptRoot\\Modules\\Greet.psd1\n", false, "Greet"},
	{"variable", "Import-Module $name\nImport-Module -Name $mod\n", false, ""},
	{"computed", "Import-Module \"$prefix.Greet\"\nImport-Module $(Get-Name)\n", false, ""},
	{"binary", "Import-Module ./bin/Tool.dll\n", false, ""},
	{"statements", "Import-Module A; Import-Module B | Out-Null\n", false, "A,B"},
	{"continuation", "Import-Module `\n  -Name Greet `\n  -Force\n", false, "Greet"},
	{"using", "using module Greet\nusing module ./lib/Other.psm1\nusing module @{ModuleName='Hash'; ModuleVersion='1.0'}\n", false, "Greet,Hash,Other"},
	{"requires", "#Requires -Version 7.0 -Modules A, @{ ModuleName = 'B'; ModuleVersion = '1.0' }\n#requires -Modules 'C' -RunAsAdministrator\n", false, "A,B,C"},
	{"fqn", "Import-Module -FullyQualifiedName @{ModuleName=\"Greet\"; ModuleVersion='1.0'}\n", false, "Greet"},
	{"line comment", "# Import-Module Decoy\nWrite-Host 1 # Import-Module Decoy2\n", false, ""},
	{"block comment", "<#\nImport-Module Decoy\n#Requires -Modules Decoy2\n#>\n", false, ""},
	{"strings", "Write-Host \"Import-Module Decoy\"\n$x = 'using module Decoy2'\n", false, ""},
	{"here-strings", "$a = @\"\nImport-Module Decoy\n\"@\n$b = @'\nImport-Module Decoy2\n'@\nImport-Module Real\n", false, "Real"},
	{"indented requires is a comment", "if ($x) {\n  Write-Host 1 #Requires -Modules Decoy\n}\n", false, ""},
	{"script block", "& { Import-Module Inner }\n", false, "Inner"},
	{"dedupe and sort", "Import-Module B\nImport-Module A\nImport-Module B\n", false, "A,B"},
	{"manifest", "@{\n  RootModule = 'Greet.psm1'\n  RequiredModules = @(\n    'A'\n    @{ ModuleName = 'B'; RequiredVersion = '2.0' },\n    \"C\"\n  )\n}\n", true, "A,B,C"},
	{"manifest single", "@{ RequiredModules = 'A' }\n", true, "A"},
	{"manifest decoy", "@{\n  # RequiredModules = @('Decoy')\n  Description = 'RequiredModules = Decoy2'\n}\n", true, ""},
	{"manifest off", "@{ RequiredModules = @('A') }\n", false, ""},
	{"inline quoted", "Import-Module -Name:'Q'\n", false, "Q"},
	{"name list", "Import-Module -Name \"A\",\"B\"\n", false, "A,B"},
	{"name array", "Import-Module -Name @(\"A\",\"B\") -MinimumVersion 5.7.1\n", false, "A,B"},
	{"in function", "function F {\n  Import-Module Inner\n}\n", false, "Inner"},
	{"in class", "class C {\n  [void] M() {\n    Import-Module Inner\n  }\n}\n", false, "Inner"},
	{"assigned", "$null = Import-Module X -PassThru\n", false, "X"},
	{"using namespace", "using namespace System.IO\n", false, ""},
	{"crlf", "#requires -Modules A\r\nImport-Module B\r\n", false, "A,B"},
	{"indented requires at line start", "if ($x) {\n  #Requires -Modules X\n}\n", false, "X"},
	{"multi-line string", "$s = 'a\nImport-Module Decoy\nb'\n", false, ""},
	{"bare ModuleName", "Import-Module -FullyQualifiedName @{ModuleName=Bare}\n", false, "Bare"},
	{"truncated array", "Import-Module Before\n$x = @(\n", false, "Before"},
	{"truncated here-string", "Import-Module Before\n$x = @\"\nImport-Module Decoy\n", false, "Before"},
	{"truncated block", "Import-Module Before\nfunction F {\n  Import-Module Inner\n", false, "Before,Inner"},
	{"empty", "", false, ""},
	{"unquoted comma list", "Import-Module A,B\nImport-Module After\n", false, "A,After,B"},
	{"name unquoted comma list", "Import-Module -Name A,B -Force\n", false, "A,B"},
	{"requires unquoted comma list", "#Requires -Modules A,B\n", false, "A,B"},
	{"alias", "ipmo Greet\n", false, "Greet"},
	{"environment path", "Import-Module $env:MODS/Greet\nImport-Module After\n", false, "After,Greet"},
	{"after a path argument", "Invoke-Pester $PSScriptRoot/tests\nImport-Module After\n", false, "After"},
	{"after a dot-sourced file", ". $PSScriptRoot/Private.ps1\nImport-Module After\n", false, "After"},
	{"after a division", "$mean = $sum/$count\nif ($mean -gt $x/$y) { Import-Module Inner }\nImport-Module After\n", false, "After,Inner"},
	{"comments in a continued list", "Import-Module A, # first\n  <# second #> 'B',\n  C\n", false, "A,B,C"},
	{"comments in an array", "Import-Module @(\n  'A' # 'Decoy'\n  <# 'Decoy2' #>\n  'B'\n)\n", false, "A,B"},
	{"comment in join-path", "Import-Module (Join-Path $PSScriptRoot 'Greet.psm1' <# 'Old.psm1' #>)\n", false, "Greet"},
	{"value flag with a list", "Import-Module -Function Get-A, 'Get-B' -Name Greet -Alias c, d\n", false, "Greet"},
	{"value flag before a name", "Import-Module -Function 'Get-A', 'Get-B' Greet\n", false, "Greet"},
	{"requires with two tables", "#Requires -Modules @{ModuleName='A'; ModuleVersion='1.0'}, @{ModuleName='B'; GUID='x'}\n", false, "A,B"},
	{"comma list in try block", "try {\n    Import-Module -Name PSScriptAnalyzer, Pester -ErrorAction Stop\n    Import-Module After\n} catch {\n    throw\n}\n", false, "After,PSScriptAnalyzer,Pester"},
	{"after a command the grammar rejects", "Write-Host 'a', b\nImport-Module Zzz\n", false, "Zzz"},
	{"continued after a rejected command", "Write-Host $x, b\n<#\nImport-Module Decoy\n#>\n$y = @'\nImport-Module Decoy2\n'@\nImport-Module A,\n  B\nusing module `\n  U\n", false, "A,B,U"},
}

func TestParseImports(t *testing.T) {
	for _, tc := range parseCases {
		t.Run(tc.name, func(t *testing.T) {
			if got := strings.Join(ParseImports([]byte(tc.src), tc.manifest), ","); got != tc.want {
				t.Errorf("ParseImports = %q, want %q", got, tc.want)
			}
		})
	}
}

func TestParseScriptSiblings(t *testing.T) {
	for _, tc := range []struct {
		name, src, want string
	}{
		{"quoted", ". \"$PSScriptRoot/Private.ps1\"\n", "Private.ps1"},
		{"bare backslash", ". $PSScriptRoot\\Private.ps1\n", "Private.ps1"},
		{"braced lowercase", ". \"${psscriptroot}/private.ps1\"\n", "private.ps1"},
		{"join-path", ". (Join-Path $PSScriptRoot 'Private.ps1')\n. (Join-Path -Path $PSScriptRoot -ChildPath \"Other.ps1\")\n", "Other.ps1,Private.ps1"},
		{"call operator", "& \"$PSScriptRoot/Build.ps1\" -Force\n", "Build.ps1"},
		{"several bare paths", ". $PSScriptRoot/A.ps1\n. ${PSScriptRoot}/B.ps1; . $PSScriptRoot/C.ps1 -Force\n. \"$PSScriptRoot/D.ps1\"\n", "A.ps1,B.ps1,C.ps1,D.ps1"},
		{"in function", "function Init {\n  . $PSScriptRoot/Private.ps1\n}\n", "Private.ps1"},
		{"single quotes do not expand", ". '$PSScriptRoot/Private.ps1'\n", ""},
		{"cwd relative", ". ./Private.ps1\n. .\\Other.ps1\n", ""},
		{"subdirectory", ". $PSScriptRoot/Private/Helper.ps1\n", ""},
		{"module", ". $PSScriptRoot/Greet.psm1\n", ""},
		{"variable", ". $helper\n", ""},
		{"comment", "# . $PSScriptRoot/Private.ps1\n", ""},
		{"run by dx pester", "Invoke-DxPester -Path (Join-Path $PSScriptRoot 'A.Describe.ps1')\n", "A.Describe.ps1"},
		{"run by dx pester positionally", "Invoke-DxPester \"$PSScriptRoot/B.Describe.ps1\"\n", "B.Describe.ps1"},
		{"run through a variable", "Invoke-DxPester -Path $file\n", ""},
		{"after a command the grammar rejects", "Write-Host 'a', b\n. $PSScriptRoot/helper.ps1\n", "helper.ps1"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			if got := strings.Join(ParseScript([]byte(tc.src), false).Siblings, ","); got != tc.want {
				t.Errorf("Siblings = %q, want %q", got, tc.want)
			}
		})
	}
}

func TestParseScriptComputed(t *testing.T) {
	for _, tc := range []struct {
		name, src string
		want      bool
	}{
		{"named module", "Import-Module Greet -Force -Prefix $prefix\n", false},
		{"module path", "Import-Module (Join-Path $PSScriptRoot 'Greet.psm1')\n", false},
		{"helper", ". $PSScriptRoot/Private.ps1\n", false},
		{"program", "& git status\n& { $x }\n", false},
		{"variable module", "Import-Module $module\n", true},
		{"one of several modules", "Import-Module Greet, $module\n", true},
		{"module name with a variable", "Import-Module \"Greet$suffix\"\n", true},
		{"splat", "Import-Module @options\n", true},
		{"piped module", "Get-Module -ListAvailable | Import-Module\n", true},
		{"variable script", ". $helper\n", true},
		{"variable path", ". \"$root/$name.ps1\"\n", true},
		{"call of a variable", "& $command\n", true},
		{"each file", "Get-ChildItem *.ps1 | ForEach-Object { . $_.FullName }\n", true},
		{"text as code", "Invoke-Expression 'Get-Greeting'\n", true},
		{"script block from text", "[scriptblock]::Create($text)\n", true},
	} {
		t.Run(tc.name, func(t *testing.T) {
			if got := ParseScript([]byte(tc.src), false).Computed; got != tc.want {
				t.Errorf("Computed = %v, want %v", got, tc.want)
			}
		})
	}
}
