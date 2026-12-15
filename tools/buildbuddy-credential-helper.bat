@if not defined REMOTE_CACHE_HEADER set "REMOTE_CACHE_HEADER=x-buildbuddy-api-key=%BUILDBUDDY_API_KEY%"
@for /f "tokens=1* delims==" %%a in ("%REMOTE_CACHE_HEADER%") do @echo {"headers":{"%%a":["%%b"]}}
