if ccall(:jl_generating_output, Cint, ()) == 1
    Sys.__init__()
    Base.reinit_stdio()
end

mode, common, root = ARGS
load(path) = Base.invokelatest(Base.include, @__MODULE__, path)
load(common)
loaded(name) = Base.invokelatest(getglobal, @__MODULE__, name)
call(name, arguments...; options...) =
    Base.invokelatest(loaded(name), arguments...; options...)

function refuse_fixed_addresses()
    instruction(code, k; yes = 0, no = 0) =
        UInt64(code) | UInt64(yes) << 16 | UInt64(no) << 24 | UInt64(k) << 32
    load, jump_equal, give = 0x20, 0x15, 0x06
    number_offset, argument_offset = 0, 16
    syscall = Sys.ARCH == :aarch64 ? 92 : 135
    refuse, allow = 0x00050000 | Libc.EPERM, 0x7fff0000
    filter = [
        instruction(load, number_offset),
        instruction(jump_equal, syscall; no = 3),
        instruction(load, argument_offset),
        instruction(jump_equal, typemax(UInt32); yes = 1),
        instruction(give, refuse),
        instruction(give, allow),
    ]
    no_new_privileges, set_seccomp, filter_mode = 38, 22, 2
    function prctl(option, value, pointer)
        status = @ccall prctl(
            option::Cint;
            value::Culong,
            pointer::Ptr{Cvoid},
            0::Culong,
            0::Culong,
        )::Cint
        systemerror("prctl", status == -1)
    end
    GC.@preserve filter begin
        program = Ref((Culong(length(filter)), pointer(filter)))
        prctl(no_new_privileges, 1, C_NULL)
        prctl(set_seccomp, filter_mode, program)
    end
end

function print_heap_addresses()
    address(size) = UInt(pointer_from_objref(Ref(ntuple(identity, size))))
    foreach(println ∘ address, 1:64)
end

function run_mode(mode, root)
    if mode == "files"
        for args in ([root], ["--sysimage=sys.so", root])
            println(first(call(:make_launcher, args, root, pwd())))
        end
    elseif mode == "shared"
        ccall(:umask, Cuint, (Cuint,), 0o077)
        launcher, claim = call(:make_launcher, [root], root, pwd())
        left_over = joinpath(launcher, "left_over")
        path = call(:lock_path, launcher)
        println(filemode(path) & 0o777 == 0o644)
        other = call(:open_lock, path)
        lock_nb = Cint(4)
        try_lock() =
            ccall(:flock, Cint, (Cint, Cint), fd(other), loaded(:LOCK_EX) | lock_nb)
        println(try_lock() == -1 && Libc.errno() == Libc.EAGAIN)
        call(:remove_launcher, launcher, claim)
        println(try_lock() == 0 && !ispath(path))
        close(other)

        mkdir(launcher)
        touch(left_over)
        touch(path)
        chmod(path, 0o444)
        again, claim = call(:make_launcher, [root], root, pwd())
        println(again == launcher && !ispath(left_over))
        call(:remove_launcher, again, claim)
        println(!ispath(launcher) && !ispath(path))
    elseif mode == "unusable"
        @eval launcher_path(::UInt64) = joinpath($root, "missing", "launcher")
        call(:fixed_heap_addresses!)
    elseif mode == "temporary"
        @eval launcher_path(::UInt64) =
            joinpath(call(:launcher_parent, joinpath($root, "missing")), "launcher")
        call(:fixed_heap_addresses!)
        foreach(println, (dirname(dirname(dirname(Sys.BINDIR))), dirname(tempname())))
    elseif mode == "home"
        call(:fixed_heap_addresses!)
        println(homedir() == joinpath(dirname(dirname(Sys.BINDIR)), "home"))
    elseif mode == "refused"
        refuse_fixed_addresses()
        call(:fixed_heap_addresses!)
        println(
            call(:personality, loaded(:ADDR_NO_RANDOMIZE)) == -1 ? "refused" : "allowed",
        )
        println(call(:in_launcher))
        println(ENV["JULIA_IMAGE_THREADS"])
        println(ENV["LD_PRELOAD"] in Libc.Libdl.dllist())
    elseif mode == "libraries"
        if call(:in_launcher)
            path = ccall(:getenv, Ptr{UInt8}, (Cstring,), "DX_LIBRARY")
            load_now = Cint(2)
            library = ccall(:dlopen, Ptr{Cvoid}, (Ptr{UInt8}, Cint), path, load_now)
            library == C_NULL && error("DX_LIBRARY cannot be loaded")
        end
        call(:fixed_heap_addresses!)
        print_heap_addresses()
        flush(stdout)
        ccall(:_exit, Cvoid, (Cint,), 0)
    elseif mode in ("heap", "ordinary")
        call(:fixed_heap_addresses!)
        foreach(println, sort!(collect(keys(ENV))))
        println(tempdir())
        println(Sys.BINDIR)
        println(cglobal(:jl_options))
        println(unsafe_load(cglobal(:__libc_stack_end, Ptr{Cvoid})))
        mode == "heap" && print_heap_addresses()
        flush(stdout)
        ccall(:_exit, Cvoid, (Cint,), 0)
    end
    return
end

Base.invokelatest(run_mode, mode, root)
