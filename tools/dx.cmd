@echo off
setlocal
set "BIN=%~dp0..\bazel-bin\cli\cli\dx.exe"
set "DX_ROOT=%~dp0.."
set "DX_STATE=%~dp0..\.dx\local\launcher"
set "DX_COPY="
set "DX_SYNC=$c=[IO.Path]::Combine($env:DX_STATE, 'dx.exe'); function M { try { $x=[IO.FileInfo]::new($c); $y=[IO.FileInfo]::new($env:BIN); return ($x.Exists -and $y.Exists -and $x.Length -eq $y.Length -and $x.LastWriteTimeUtc -eq $y.LastWriteTimeUtc) } catch { return $false } }; function O { try { foreach ($f in [IO.Directory]::GetFiles($env:DX_STATE, 'dx.exe.old.*')) { try { [IO.File]::Delete($f) } catch { } } } catch { } }; O; $k=[datetime]::UtcNow.AddHours(-24); try { foreach ($f in [IO.Directory]::GetFiles($env:DX_STATE)) { if ([IO.Path]::GetFileName($f) -match '^(dx\.exe|built|inputs|hashes|prehash|query|deps|dc)\.[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$' -and [IO.File]::GetLastWriteTimeUtc($f) -lt $k) { try { [IO.File]::Delete($f) } catch { } } } } catch { }; if (M) { exit 0 }; if (-not [IO.File]::Exists($env:BIN)) { exit 2 }; $g=[guid]::NewGuid().ToString(); $n=$c + '.' + $g; try { [IO.File]::Copy($env:BIN, $n); if (-not (M)) { if ([IO.File]::Exists($c)) { [IO.File]::Move($c, $c + '.old.' + $g) }; [IO.File]::Move($n, $c) } } catch { }; try { [IO.File]::Delete($n) } catch { }; O; if (M) { exit 0 }; exit 2"
set "DX_HASH=function H($pre, $in, $after) { $o=New-Object System.Collections.Generic.List[string]; if (-not $in) { $in=[IO.Path]::Combine($env:DX_STATE, 'inputs') }; $ls=@([IO.File]::ReadAllLines($in)); if (-not $pre) { $ls+=@('.bazelrc', '.bazelversion', 'user.bazelrc', '.dx/bazelrc', 'MODULE.bazel', 'MODULE.bazel.lock', 'cargo-bazel-lock.json') }; $a=[Security.Cryptography.SHA256]::Create(); foreach ($l in $ls) { $f=$l.TrimStart('/').TrimStart(':').Replace(':', '/'); if (-not $f) { continue }; if ($pre) { $m=$false; foreach ($x in $pre) { if ($f.StartsWith($x)) { $m=$true } }; if (-not $m) { continue } }; $p=[IO.Path]::Combine($env:DX_ROOT, $f); if ($after -and [IO.File]::Exists($p) -and [IO.File]::GetLastWriteTimeUtc($p) -gt [IO.File]::GetLastWriteTimeUtc($after)) { $o.Add('unbuilt  ' + $f) } elseif ([IO.File]::Exists($p)) { $o.Add([BitConverter]::ToString($a.ComputeHash([IO.File]::ReadAllBytes($p))).Replace('-', '').ToLowerInvariant() + '  ' + $f) } else { $o.Add('missing  ' + $f) } }; return ,$o.ToArray() }; function C($pre) { $n=@(H $pre); $o=@(); foreach ($l in [IO.File]::ReadAllLines([IO.Path]::Combine($env:DX_STATE, 'hashes'))) { $f=$l.Substring($l.IndexOf('  ') + 2); $m=-not $pre; foreach ($x in $pre) { if ($f.StartsWith($x)) { $m=$true } }; if ($m) { $o+=$l } }; return ($n -join [char]10) -ceq ($o -join [char]10) }"
if /i "%~1"=="worktree" if /i "%~2"=="hook" if /i "%~3"=="git" exit /b 0
if /i "%~1"=="worktree" if /i "%~2"=="hook" if exist "%DX_STATE%\dx.exe" set "BIN=%DX_STATE%\dx.exe"
if /i "%~1"=="worktree" if /i "%~2"=="hook" if exist "%BIN%" goto run
if /i "%~1"=="worktree" if /i "%~2"=="hook" if /i "%~3"=="bazel" exit /b 0
set "DX_MD="
if exist "%DX_ROOT%\.git" for /f "delims=" %%G in ('git -C "%DX_ROOT%" config --get merge.dx-module-lock.driver 2^>nul') do set "DX_MD=%%G"
if exist "%DX_ROOT%\.git" if not "%DX_MD%"=="sh tools/lock-merge %%O %%A %%B %%P" git -C "%DX_ROOT%" config merge.dx-module-lock.driver "sh tools/lock-merge %%O %%A %%B %%P" >nul 2>&1
for %%P in ("%DX_ROOT%") do set "DX_SELF=%%~fP"
set "DX_HERE=%CD%"
:dxup
if not exist "%DX_HERE%\cli\cli\BUILD.bazel" goto dxnext
findstr /b /c:"    name = \"rules_dx\"," "%DX_HERE%\MODULE.bazel" >nul 2>&1
if not errorlevel 1 goto dxfound
:dxnext
set "DX_UP="
for %%P in ("%DX_HERE%\..") do set "DX_UP=%%~fP"
if /i "%DX_UP%"=="%DX_HERE%" goto dxself
set "DX_HERE=%DX_UP%"
goto dxup
:dxfound
set "DX_EXE="
for %%P in ("%DX_HERE%\..") do if /i "%%~nxP"=="execroot" if exist "%%~fP\DO_NOT_BUILD_HERE" set "DX_EXE=%%~fP\DO_NOT_BUILD_HERE"
if not defined DX_EXE goto dxchecked
if defined DX_REDIR goto dxnext
set "DX_SRC="
set /p DX_SRC=<"%DX_EXE%"
if not defined DX_SRC goto dxnext
for %%Q in ("%DX_SRC%") do set "DX_HERE=%%~fQ"
set "DX_REDIR=1"
goto dxup
:dxchecked
if /i "%DX_HERE%"=="%DX_SELF%" goto dxself
if not exist "%DX_HERE%\tools\dx.cmd" goto dxself
"%DX_HERE%\tools\dx.cmd" %*
:dxself
rem Outside CI, a BuildBuddy key in the environment turns on --config=bb-ro through this file, which .bazelrc imports.
rem Without a key the file goes away, since BuildBuddy refuses a missing key. Keep in sync with tools/dx.
set "DX_RCACHE=%DX_ROOT%\.dx\local\remote_cache.bazelrc"
set "DX_KEYED="
if defined BUILDBUDDY_API_KEY set "DX_KEYED=1"
if defined REMOTE_CACHE_HEADER set "DX_KEYED=1"
if /i "%CI%"=="true" set "DX_KEYED="
if "%CI%"=="1" set "DX_KEYED="
if /i "%CI%"=="yes" set "DX_KEYED="
if not defined DX_KEYED if exist "%DX_RCACHE%" del /q "%DX_RCACHE%" 2>nul
if defined DX_KEYED if not exist "%DX_ROOT%\.dx\local" mkdir "%DX_ROOT%\.dx\local" 2>nul
if defined DX_KEYED if not exist "%DX_RCACHE%" (echo common --config=bb-ro)>"%DX_RCACHE%" 2>nul
rem --help, <command> --help and version only print text, so they never wait on a build: they run the last built dx,
rem and without one the launcher prints its own text. Keep in sync with tools/dx.
set "DX_TEXT="
if /i "%~1"=="--help" set "DX_TEXT=1"
if /i "%~1"=="-h" set "DX_TEXT=1"
if /i "%~1"=="version" set "DX_TEXT=1"
if /i "%~2"=="--help" set "DX_TEXT=1"
if /i "%~2"=="-h" set "DX_TEXT=1"
if not defined DX_TEXT goto dxnotext
if exist "%DX_STATE%\dx.exe" set "BIN=%DX_STATE%\dx.exe"
if exist "%BIN%" goto run
if /i "%~1"=="version" (
  echo dx: not built yet; run tools\dx --version to build it
) else (
  echo usage: tools\dx ^<command^> [args]
  echo tools\dx builds dx from this checkout on first use; run tools\dx --version to build it, then tools\dx --help lists the commands.
)
exit /b 0
:dxnotext
rem A release checkout pins the released dx in cli\prebuilt\pins.bzl. Run that dx instead of building one when the
rem checkout is that release: a git checkout at its release tag with no tracked edits, or a release archive.
rem DX_PIN prints "version url sha256 path" and fails when the checkout does not match. It spells a double quote
rem as [char]34 because one would end the -Command string. Keep in sync with tools/dx.
set "DX_PBV="
set "DX_PBU="
set "DX_PBS="
set "DX_PBB="
set "DX_PIN=try { $r=$env:DX_ROOT; $q=[char]34; switch ($env:PROCESSOR_ARCHITECTURE) { 'AMD64' { $k='windows_x86_64' } 'ARM64' { $k='windows_arm64' } default { exit 1 } }; $v=''; $u=''; $s=''; $in=$false; foreach ($l in [IO.File]::ReadAllLines([IO.Path]::Combine($r, 'cli', 'prebuilt', 'pins.bzl'))) { if ($l.StartsWith('DX_VERSION = ' + $q)) { $v=$l.Substring(13).Trim($q) } elseif ($l.StartsWith('URL_TEMPLATE = ' + $q)) { $u=$l.Substring(15).Trim($q) } elseif ($l -ceq ('    ' + $q + 'dx' + $q + ': {')) { $in=$true } elseif ($l.StartsWith('    }')) { $in=$false } elseif ($in -and $l.StartsWith('        ' + $q + $k + $q + ': ' + $q) -and $l.EndsWith($q + ',')) { $s=$l.Substring($k.Length + 13).TrimEnd(',').TrimEnd($q) } }; if ((-not $v) -or $v -eq '0.0.0' -or (-not $u) -or (-not $s)) { exit 1 }; $g=[IO.Path]::Combine($r, '.git'); if ([IO.Directory]::Exists($g) -or [IO.File]::Exists($g)) { $h=git -C $r rev-parse -q --verify HEAD; if ($LASTEXITCODE -ne 0 -or (-not $h)) { exit 1 }; $t=git -C $r rev-parse -q --verify ('refs/tags/v' + $v + '^{commit}'); if ($LASTEXITCODE -ne 0 -or $h -ne $t) { exit 1 }; git -C $r diff --quiet HEAD --; if ($LASTEXITCODE -ne 0) { exit 1 } }; $c=$env:XDG_CACHE_HOME; if ($c -and -not [IO.Path]::IsPathRooted($c)) { $c=$null }; if (-not $c) { if ($env:HOME) { $c=[IO.Path]::Combine($env:HOME, '.cache') } else { $c=$env:LOCALAPPDATA } }; if (-not $c) { exit 1 }; $b=[IO.Path]::Combine($c, 'dx', 'prebuilt', $s, 'dx.exe').Replace('/', '\'); $a='dx-windows-' + $k.Substring(8); [Console]::Out.WriteLine($v + ' ' + $u.Replace('{version}', $v).Replace('{asset}', $a) + ' ' + $s + ' ' + $b); exit 0 } catch { exit 1 }"
if exist "%DX_ROOT%\cli\prebuilt\pins.bzl" for /f "tokens=1-3,*" %%A in ('powershell -NoProfile -NonInteractive -Command "%DX_PIN%"') do (
  set "DX_PBV=%%A"
  set "DX_PBU=%%B"
  set "DX_PBS=%%C"
  set "DX_PBB=%%D"
)
if not defined DX_PBB goto dxnopb
if exist "%DX_PBB%" goto dxpbrun
call :dxfetch
if not errorlevel 1 goto dxpbrun
echo dx: cannot fetch the released dx %DX_PBV%; building //cli/cli:dx instead 1>&2
goto dxnopb
:dxpbrun
set "BIN=%DX_PBB%"
goto run
:dxnopb
rem Worktree add and release run the last built dx without a stale check or a build, unless a worktree source
rem has changed since that dx. Keep the list and the prefixes in sync with tools/dx.
set "DX_FAST="
if /i "%~1"=="worktree" if /i "%~2"=="add" set "DX_FAST=1"
if /i "%~1"=="worktree" if /i "%~2"=="release" set "DX_FAST=1"
if defined DX_FAST call powershell -NoProfile -NonInteractive -Command "try { %DX_HASH%; $s=$env:DX_STATE; $b=[IO.Path]::Combine($s, 'built'); $i=[IO.Path]::Combine($s, 'inputs'); if (-not ([IO.File]::Exists($b) -and [IO.File]::Exists($i) -and [IO.File]::Exists([IO.Path]::Combine($s, 'hashes')))) { exit 0 }; $t=[IO.File]::GetLastWriteTimeUtc($b); $g=$false; foreach ($l in [IO.File]::ReadAllLines($i)) { $f=$l.TrimStart('/').TrimStart(':').Replace(':', '/'); if (($f.StartsWith('cli/worktree/') -or $f.StartsWith('cli/process/')) -and [IO.File]::GetLastWriteTimeUtc([IO.Path]::Combine($env:DX_ROOT, $f)) -gt $t) { $g=$true } }; if (-not $g) { exit 0 }; if (C @('cli/worktree/', 'cli/process/')) { exit 0 }; exit 1 } catch { exit 0 }"
if defined DX_FAST if errorlevel 1 (
  echo dx: worktree sources are newer than the built dx; rebuilding 1>&2
  set "DX_FAST="
)
if defined DX_FAST if exist "%DX_STATE%\dx.exe" set "BIN=%DX_STATE%\dx.exe"
if defined DX_FAST if exist "%BIN%" goto run
call powershell -NoProfile -NonInteractive -Command "try { %DX_HASH%; $s=$env:DX_STATE; $b=[IO.Path]::Combine($s, 'built'); $i=[IO.Path]::Combine($s, 'inputs'); $h=[IO.Path]::Combine($s, 'hashes'); if (-not ([IO.File]::Exists($env:BIN) -and [IO.File]::Exists($b) -and [IO.File]::Exists($i) -and [IO.File]::Exists($h))) { exit 1 }; if (([IO.FileInfo]::new($i).Length -eq 0) -or ([IO.FileInfo]::new($h).Length -eq 0)) { exit 1 }; $t=[IO.File]::GetLastWriteTimeUtc($b); $p=@([IO.File]::ReadAllLines($i) | ForEach-Object { $_.TrimStart('/').TrimStart(':').Replace(':', '/') }) + @('.bazelrc', '.bazelversion', 'user.bazelrc', '.dx/bazelrc', 'MODULE.bazel', 'MODULE.bazel.lock', 'cargo-bazel-lock.json'); $g=$false; foreach ($f in $p) { if ([IO.File]::GetLastWriteTimeUtc([IO.Path]::Combine($env:DX_ROOT, $f)) -gt $t) { $g=$true } }; if ($g) { if (-not (C $null)) { exit 1 }; [IO.File]::SetLastWriteTimeUtc($b, [datetime]::UtcNow) } } catch { exit 1 }; %DX_SYNC%"
set "DX_EC=%errorlevel%"
if "%DX_EC%"=="2" goto run
if not "%DX_EC%"=="0" goto dxbuild
set "BIN=%DX_STATE%\dx.exe"
goto run
:dxbuild
call :dxbazelisk
if not exist "%DX_STATE%" mkdir "%DX_STATE%"
if not exist "%DX_STATE%\CACHEDIR.TAG" (echo Signature: 8a477f597d28d172789f06886806bc55& echo # Rebuildable copy of dx kept by tools/dx.cmd; see https://bford.info/cachedir/) > "%DX_STATE%\CACHEDIR.TAG" 2>nul
set "DX_TAG="
for /f %%G in ('powershell -NoProfile -NonInteractive -Command "[guid]::NewGuid().ToString()"') do set "DX_TAG=%%G"
if not defined DX_TAG (
  echo dx: powershell is needed to rebuild dx 1>&2
  exit /b 1
)
type nul > "%DX_STATE%\built.%DX_TAG%"
rem The inputs are hashed before the build so that a file edited while it runs is never recorded as built.
call powershell -NoProfile -NonInteractive -Command "try { %DX_HASH%; $i=[IO.Path]::Combine($env:DX_STATE, 'inputs'); if ([IO.File]::Exists($i) -and [IO.FileInfo]::new($i).Length -gt 0) { [IO.File]::WriteAllLines([IO.Path]::Combine($env:DX_STATE, 'prehash.' + $env:DX_TAG), (H $null)) } } catch { try { [IO.File]::Delete([IO.Path]::Combine($env:DX_STATE, 'prehash.' + $env:DX_TAG)) } catch { } }; exit 0"
pushd "%DX_ROOT%"
set "DX_RC=--nohome_rc --nosystem_rc"
if "%BAZEL_TEST%"=="" set "DX_RC="
set "DX_DC="
set "DX_CI="
if /i "%CI%"=="true" set "DX_CI=1"
if "%CI%"=="1" set "DX_CI=1"
if /i "%CI%"=="yes" set "DX_CI=1"
if not defined DX_RC if not defined DX_CI call powershell -NoProfile -NonInteractive -Command "$w=[IO.Path]::GetFullPath($env:DX_ROOT); $seen=@{}; $global:g=$false; function U($t) { if ($t.Length -gt 1 -and ($t[0] -eq [char]34 -or $t[0] -eq [char]39) -and $t[-1] -eq $t[0]) { $t.Substring(1, $t.Length - 2) } else { $t } }; function S($f, $d) { if ($d -gt 16 -or $seen.ContainsKey($f)) { return $false }; $seen[$f]=1; try { $ls=[IO.File]::ReadAllLines($f) } catch { return $false }; foreach ($l in $ls) { $l=$l.Trim(); if ($l.StartsWith('#')) { continue }; $ws=@($l -split '\s+' | Where-Object { $_ } | ForEach-Object { U $_ }); if ($ws.Count -eq 0) { continue }; if ($ws[0] -ceq 'import' -or $ws[0] -ceq 'try-import') { $t=(U $l.Substring($ws[0].Length).Trim()).Replace(('{0}workspace{0}' -f [char]37), $w); if (-not [IO.Path]::IsPathRooted($t)) { $t=[IO.Path]::Combine($w, $t) }; if (S $t ($d + 1)) { return $true }; continue }; foreach ($t in $ws) { $t=$t.TrimStart([char]34, [char]39); if ($t.StartsWith('--disk_cache', 'Ordinal') -or $t.StartsWith('--nodisk_cache', 'Ordinal')) { return $true }; foreach ($n in @('--experimental_disk_cache_gc_max_size', '--experimental_disk_cache_gc_max_age')) { if ($t -ceq $n -or $t.StartsWith($n + '=', 'Ordinal')) { $global:g=$true } } } }; return $false }; $c=$env:XDG_CACHE_HOME; if ($c -and -not [IO.Path]::IsPathRooted($c)) { $c=$null }; if (-not $c) { if ($env:HOME) { $c=[IO.Path]::Combine($env:HOME, '.cache') } else { $c=$env:LOCALAPPDATA } }; if (-not $c) { exit 0 }; $h=$env:HOME; if (-not $h) { $h=$env:USERPROFILE }; $r=@([IO.Path]::Combine($w, '.bazelrc')); if ($h) { $r+=[IO.Path]::Combine($h, '.bazelrc') }; if ($env:ProgramData) { $r+=[IO.Path]::Combine($env:ProgramData, 'bazel.bazelrc') }; foreach ($f in $r) { if (S $f 0) { exit 0 } }; $o=[char]34 + '--disk_cache=' + [IO.Path]::Combine($c, 'dx', 'disk-cache').Replace('/', '\') + [char]34; if (-not $global:g) { $o+=' --experimental_disk_cache_gc_max_size=20G --experimental_disk_cache_gc_max_age=14d' }; $o" > "%DX_STATE%\dc.%DX_TAG%"
if exist "%DX_STATE%\dc.%DX_TAG%" set /p DX_DC=<"%DX_STATE%\dc.%DX_TAG%"
del /q "%DX_STATE%\dc.%DX_TAG%" 2>nul
echo dx: building //cli/cli:dx 1>&2
REM DX_LAUNCHER_BAZEL_FLAGS holds plain flags, no cmd metacharacters. Keep in sync with tools/dx.
call bazel %DX_RC% build %DX_DC% --curses=no --show_progress_rate_limit=30 --progress_report_interval=30 --show_result=0 --ui_event_filters=-info %DX_LAUNCHER_BAZEL_FLAGS% //cli/cli:dx 1>&2
set "DX_EC=%errorlevel%"
set "DX_FAIL=%DX_EC%"
set "DX_REPIN="
if not "%DX_FAIL%"=="0" call :dxwantsrepin %*
if "%DX_FAIL%"=="0" goto dxbuilt
if not defined DX_REPIN goto dxbuilt
echo dx: //cli/cli:dx does not build; repinning the Cargo lock (CARGO_BAZEL_REPIN=1) and building it again 1>&2
setlocal
rem Keep in sync with the SetId::Cargo plan env in cli/update/src/backend.rs.
set "CARGO_BAZEL_REPIN=1"
call bazel %DX_RC% build %DX_DC% --curses=no --show_progress_rate_limit=30 --progress_report_interval=30 --show_result=0 --ui_event_filters=-info %DX_LAUNCHER_BAZEL_FLAGS% //cli/cli:dx 1>&2
endlocal & set "DX_FAIL=%errorlevel%"
:dxbuilt
if not "%DX_FAIL%"=="0" (
  popd
  if not defined DX_REPIN echo dx: if a Cargo.toml dependency changed, run tools\dx update --apply dx_crates to repin 1>&2
  if exist "%DX_STATE%\dx.exe" (
    echo dx: //cli/cli:dx does not build; running the previous dx 1>&2
    del /q "%DX_STATE%\*.%DX_TAG%" 2>nul
    set "BIN=%DX_STATE%\dx.exe"
    goto run
  )
  echo dx: bazel build //cli/cli:dx failed 1>&2
  del /q "%DX_STATE%\*.%DX_TAG%" 2>nul
  exit /b 1
)
call powershell -NoProfile -NonInteractive -Command "%DX_SYNC%"
if "%errorlevel%"=="0" set "DX_COPY=1"
set "DX_REPO_FLAGS="
set "DX_REPO=@($env:DX_LAUNCHER_BAZEL_FLAGS -split '\s+' | Where-Object { $_ -match '^--((lockfile_mode|repo_env|override_repository|override_module|registry|vendor_dir|distdir|repository_cache|repo_contents_cache|downloader_config|check_direct_dependencies|allow_yanked_versions|check_bazel_compatibility|deleted_packages|package_path)=|(no)?(repository_disable_download|ignore_dev_dependency|enable_platform_specific_config)(=|$))' }) -join ' '"
if defined DX_LAUNCHER_BAZEL_FLAGS for /f "delims=" %%F in ('powershell -NoProfile -NonInteractive -Command "%DX_REPO%"') do set "DX_REPO_FLAGS=%%F"
REM A plain query follows every select() branch and fetches repos only other platforms use. Keep in sync with tools/dx.
> "%DX_STATE%\deps.%DX_TAG%" echo let s = set(//cli/cli:dx
call bazel %DX_RC% cquery --noshow_progress --ui_event_filters=-info %DX_LAUNCHER_BAZEL_FLAGS% --track_incremental_state --keep_state_after_build --output=starlark "--starlark:expr=repr('//' + target.label.package + ':' + target.label.name) if target.label.repo_name == '' else ''" "deps(//cli/cli:dx)" >> "%DX_STATE%\deps.%DX_TAG%"
set "DX_EC=%errorlevel%"
if not "%DX_EC%"=="0" goto dxqchk
>> "%DX_STATE%\deps.%DX_TAG%" echo ^) in kind^('source file', $s^) + buildfiles^($s^)
call bazel %DX_RC% query --noshow_progress --ui_event_filters=-info,-warning %DX_REPO_FLAGS% "--query_file=%DX_STATE%\deps.%DX_TAG%" > "%DX_STATE%\query.%DX_TAG%"
set "DX_EC=%errorlevel%"
:dxqchk
if not "%DX_EC%"=="0" (
  popd
  echo dx: bazel query for the inputs of //cli/cli:dx failed; running the fresh dx anyway 1>&2
  del /q "%DX_STATE%\*.%DX_TAG%" 2>nul
  goto dxcopy
)
popd
findstr /b /c:"//" "%DX_STATE%\query.%DX_TAG%" > "%DX_STATE%\inputs.%DX_TAG%"
del /q "%DX_STATE%\query.%DX_TAG%"
rem With the same input list as before the build, the hashes taken before it are exact. Otherwise the new inputs were
rem not hashed before the build: hash them now and record the ones the build touched as unbuilt. Keep in sync with tools/dx.
call powershell -NoProfile -NonInteractive -Command "try { %DX_HASH%; $s=$env:DX_STATE; $t=$env:DX_TAG; $o=[IO.Path]::Combine($s, 'inputs'); $n=[IO.Path]::Combine($s, 'inputs.' + $t); $p=[IO.Path]::Combine($s, 'prehash.' + $t); $h=[IO.Path]::Combine($s, 'hashes.' + $t); if ([IO.File]::Exists($p) -and [IO.File]::Exists($o) -and ([IO.File]::ReadAllText($o) -ceq [IO.File]::ReadAllText($n))) { [IO.File]::Move($p, $h) } else { [IO.File]::WriteAllLines($h, (H $null $n ([IO.Path]::Combine($s, 'built.' + $t)))) }; [IO.File]::Delete($o); [IO.File]::Move($n, $o); exit 0 } catch { exit 1 }"
if errorlevel 1 (
  echo dx: cannot hash the inputs of //cli/cli:dx 1>&2
  del /q "%DX_STATE%\*.%DX_TAG%" 2>nul
  goto dxcopy
)
move /y "%DX_STATE%\hashes.%DX_TAG%" "%DX_STATE%\hashes" >nul
move /y "%DX_STATE%\built.%DX_TAG%" "%DX_STATE%\built" >nul
del /q "%DX_STATE%\*.%DX_TAG%" 2>nul
:dxcopy
if defined DX_COPY set "BIN=%DX_STATE%\dx.exe"
:run
"%BIN%" %*
exit /b %errorlevel%

:dxwantsrepin
if /i not "%~1"=="update" exit /b 0
set "DX_APPLY="
set "DX_SEL=0"
:dxwantsloop
shift
if "%~1"=="" goto dxwantsend
if /i "%~1"=="--apply" (set "DX_APPLY=1" & goto dxwantsloop)
if /i "%~1"=="--frozen" exit /b 0
if /i "%~1"=="--offline" exit /b 0
set "DX_WORD=%~1"
if "%DX_WORD:~0,1%"=="-" goto dxwantsloop
if /i not "%~1"=="dx_crates" exit /b 0
set /a DX_SEL+=1
goto dxwantsloop
:dxwantsend
if not defined DX_APPLY exit /b 0
if %DX_SEL% GTR 1 exit /b 0
set "DX_REPIN=1"
exit /b 0

rem Downloads DX_PBU to DX_PBB through a temp file and keeps it only when its sha256 is DX_PBS. Fails when curl
rem cannot fetch it or the sha256 does not match.
:dxfetch
for %%P in ("%DX_PBB%") do set "DX_PBD=%%~dpP"
echo dx: fetching the released dx %DX_PBV% to %DX_PBD% 1>&2
if not exist "%DX_PBD%" mkdir "%DX_PBD%" 2>nul
set "DX_PBT=%DX_PBB%.%RANDOM%%RANDOM%"
call curl -fsSL --proto =https --tlsv1.2 --retry 3 -o "%DX_PBT%" "%DX_PBU%"
if errorlevel 1 (
  del /q "%DX_PBT%" 2>nul
  exit /b 1
)
call powershell -NoProfile -NonInteractive -Command "$t=$env:DX_PBT; try { $f=[IO.File]::OpenRead($t); try { $h=[BitConverter]::ToString([Security.Cryptography.SHA256]::Create().ComputeHash($f)).Replace('-', '').ToLowerInvariant() } finally { $f.Dispose() }; if ($h -ne $env:DX_PBS) { [IO.File]::Delete($t); [Console]::Error.WriteLine('dx: the released dx download does not match its sha256 in cli/prebuilt/pins.bzl'); exit 1 }; try { [IO.File]::Move($t, $env:DX_PBB) } catch { [IO.File]::Delete($t); if (-not [IO.File]::Exists($env:DX_PBB)) { exit 1 } }; exit 0 } catch { try { [IO.File]::Delete($t) } catch { }; exit 1 }"
exit /b %errorlevel%

rem Puts the Bazelisk pinned in tools\bazelisk\pin.env on PATH as bazel when there is no bazel, fetching it into the
rem user cache the first time. Keep in sync with tools/dx.
:dxbazelisk
where bazel >nul 2>&1 && exit /b 0
if not exist "%DX_ROOT%\tools\bazelisk\pin.env" exit /b 0
for /f "usebackq tokens=1,* delims==" %%A in ("%DX_ROOT%\tools\bazelisk\pin.env") do set "%%A=%%B"
set "BZ_CACHE=%LOCALAPPDATA%"
if defined HOME set "BZ_CACHE=%HOME%\.cache"
if not defined XDG_CACHE_HOME goto dxbzc
if "%XDG_CACHE_HOME:~1,1%"==":" set "BZ_CACHE=%XDG_CACHE_HOME%"
:dxbzc
if not defined BZ_CACHE exit /b 0
set "BZ_ARCH=amd64"
set "BZ_SUM=%BAZELISK_SHA256_WINDOWS_AMD64%"
if /i "%PROCESSOR_ARCHITECTURE%"=="ARM64" set "BZ_ARCH=arm64"
if /i "%PROCESSOR_ARCHITECTURE%"=="ARM64" set "BZ_SUM=%BAZELISK_SHA256_WINDOWS_ARM64%"
set "BZ_DIR=%BZ_CACHE%\dx\bazelisk\%BAZELISK_VERSION%"
if exist "%BZ_DIR%\bazel.exe" goto dxbzpath
echo dx: bazel is not on PATH; fetching Bazelisk %BAZELISK_VERSION% to %BZ_DIR% 1>&2
if not exist "%BZ_DIR%" mkdir "%BZ_DIR%" 2>nul
set "BZ_PART=%BZ_DIR%\bazel.exe.%RANDOM%%RANDOM%"
call curl -fsSL --proto =https --tlsv1.2 --retry 3 -o "%BZ_PART%" "https://github.com/bazelbuild/bazelisk/releases/download/v%BAZELISK_VERSION%/bazelisk-windows-%BZ_ARCH%.exe"
if errorlevel 1 (
  del /q "%BZ_PART%" 2>nul
  echo dx: cannot download Bazelisk from github.com; allow it in the network settings or put bazel on PATH 1>&2
  exit /b 1
)
set "BZ_GOT="
for /f "skip=1 tokens=*" %%H in ('certutil -hashfile "%BZ_PART%" SHA256') do if not defined BZ_GOT set "BZ_GOT=%%H"
set "BZ_GOT=%BZ_GOT: =%"
if /i not "%BZ_GOT%"=="%BZ_SUM%" (
  del /q "%BZ_PART%" 2>nul
  echo dx: the Bazelisk download does not match its sha256 in tools/bazelisk/pin.env 1>&2
  exit /b 1
)
move /y "%BZ_PART%" "%BZ_DIR%\bazel.exe" >nul 2>&1
del /q "%BZ_PART%" 2>nul
if not exist "%BZ_DIR%\bazel.exe" exit /b 1
:dxbzpath
set "PATH=%BZ_DIR%;%PATH%"
set "BZ_PIN=%USE_BAZEL_VERSION%"
if not defined USE_BAZEL_VERSION if exist "%DX_ROOT%\.bazelversion" set /p BZ_PIN=<"%DX_ROOT%\.bazelversion"
set "BZ_FORK=bazelbuild"
if defined BZ_PIN for /f "tokens=1,2 delims=/" %%A in ("%BZ_PIN%") do if not "%%B"=="" set "BZ_FORK=%%A"
if not defined BAZELISK_BASE_URL set "BAZELISK_BASE_URL=https://github.com/%BZ_FORK%/bazel/releases/download"
exit /b 0
