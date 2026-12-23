mode, common, root = ARGS
include(common)

if mode == "files"
    for args in (String[], ["--sysimage=sys.so"])
        println(first(make_launcher(args, root, pwd())))
    end
elseif mode == "shared"
    ccall(:umask, Cuint, (Cuint,), 0o077)
    launcher, claim = make_launcher(String[], root, pwd())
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
    again, claim = make_launcher(String[], root, pwd())
    println(again == launcher && !ispath(left_over))
    remove_launcher(again, claim)
    println(!ispath(launcher) && !ispath(path))
elseif mode == "home"
    fixed_heap_addresses!()
    println(homedir() == joinpath(dirname(dirname(Sys.BINDIR)), "home"))
end
