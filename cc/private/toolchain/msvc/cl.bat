@echo off
setlocal
set "config_map="
for /f "tokens=1,2 delims=@/\" %%a in ("%~1") do if "%%a"=="bazel-out" set config_map="/pathmap:%CD%\bazel-out\%%b=bazel-out\cfg"
cl.exe /experimental:deterministic %config_map% "/pathmap:%CD%=." %*
