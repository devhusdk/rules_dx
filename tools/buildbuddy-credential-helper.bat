@if "%REMOTE_CACHE_HEADER%"=="" if not "%BUILDBUDDY_API_KEY%"=="" set "REMOTE_CACHE_HEADER=x-buildbuddy-api-key=%BUILDBUDDY_API_KEY%"
@if "%REMOTE_CACHE_HEADER%"=="" (echo {"headers":{}}& exit /b 0)
@for /f "tokens=1* delims==" %%a in ("%REMOTE_CACHE_HEADER%") do @echo {"headers":{"%%a":["%%b"]}}
