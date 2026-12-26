for name in (:CPU_NAME, :CPU_THREADS, :EFFECTIVE_CPU_THREADS, :SC_CLK_TCK, :PAGESIZE)
    Core.println(String(name), "=", getfield(Sys, name))
end
ccall(:_exit, Cvoid, (Cint,), 0)
