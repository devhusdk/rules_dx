if ccall(:jl_generating_output, Cint, ()) == 1
    Sys.__init__()
    Base.reinit_stdio()
end

mode, common, root = ARGS
include(common)

if mode == "files"
    for args in ([root], ["--sysimage=sys.so", root])
        println(first(make_launcher(args, root, pwd())))
    end
elseif mode == "shared"
    ccall(:umask, Cuint, (Cuint,), 0o077)
    launcher, claim = make_launcher([root], root, pwd())
    left_over = joinpath(launcher, "left_over")
    path = lock_path(launcher)
    println(filemode(path) & 0o777 == 0o644)
    other = open_lock(path)
    lock_nb = Cint(4)
    try_lock() = ccall(:flock, Cint, (Cint, Cint), fd(other), LOCK_EX | lock_nb)
    println(try_lock() == -1 && Libc.errno() == Libc.EAGAIN)
    remove_launcher(launcher, claim)
    println(try_lock() == 0 && !ispath(path))
    close(other)

    mkdir(launcher)
    touch(left_over)
    touch(path)
    chmod(path, 0o444)
    again, claim = make_launcher([root], root, pwd())
    println(again == launcher && !ispath(left_over))
    remove_launcher(again, claim)
    println(!ispath(launcher) && !ispath(path))
elseif mode == "unusable"
    launcher_path(::UInt64) = joinpath(root, "missing", "launcher")
    fixed_heap_addresses!()
elseif mode == "temporary"
    launcher_path(::UInt64) = joinpath(launcher_parent(joinpath(root, "missing")), "launcher")
    fixed_heap_addresses!()
    foreach(println, (dirname(dirname(dirname(Sys.BINDIR))), dirname(tempname())))
elseif mode == "home"
    fixed_heap_addresses!()
    println(homedir() == joinpath(dirname(dirname(Sys.BINDIR)), "home"))
elseif mode in ("heap", "ordinary")
    fixed_heap_addresses!()
    foreach(println, sort!(collect(keys(ENV))))
    println(tempdir())
    println(Sys.BINDIR)
    println(cglobal(:jl_options))
    println(unsafe_load(cglobal(:__libc_stack_end, Ptr{Cvoid})))
    mode == "heap" && println(objectid(Ref(1)))
    flush(stdout)
    ccall(:_exit, Cvoid, (Cint,), 0)
end
