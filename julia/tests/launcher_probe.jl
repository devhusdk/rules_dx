const PROCESS_QUERY_LIMITED_INFORMATION = 0x00001000

function launcher_reads()
    launcher = ccall(:uv_os_getppid, Cint, ())
    handle = ccall(
        (:OpenProcess, "kernel32"),
        stdcall,
        Ptr{Cvoid},
        (UInt32, Cint, UInt32),
        PROCESS_QUERY_LIMITED_INFORMATION,
        0,
        launcher,
    )
    handle == C_NULL &&
        error("cannot open the launcher: $(Base.Libc.FormatMessage())")
    counters = zeros(UInt64, 6)
    counted = ccall(
        (:GetProcessIoCounters, "kernel32"),
        stdcall,
        Cint,
        (Ptr{Cvoid}, Ptr{UInt64}),
        handle,
        counters,
    )
    counted == 0 && error(
        "cannot read the launcher's counters: $(Base.Libc.FormatMessage())",
    )
    ccall((:CloseHandle, "kernel32"), stdcall, Cint, (Ptr{Cvoid},), handle)
    return first(counters)
end

println(launcher_reads())
foreach(println, ARGS)
exit(3)
