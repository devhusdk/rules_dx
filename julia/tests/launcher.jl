mode, common, root = ARGS
include(common)

if mode == "files"
    for args in (String[], ["--sysimage=sys.so"])
        println(first(make_launcher(args, root, pwd())))
    end
elseif mode == "shared"
    first_launcher, claim = make_launcher(String[], root, pwd())
    in_use = joinpath(first_launcher, "in_use")
    touch(in_use)
    command = `$(Base.julia_cmd()) --startup-file=no $PROGRAM_FILE second $common $root`
    second = open(command)
    blocked = Regex("-> FLOCK .* $(getpid(second)) ")
    while process_running(second) && !occursin(blocked, read("/proc/locks", String))
        sleep(0.05)
    end
    println(isfile(in_use))
    remove_launcher(first_launcher, claim)
    println(first_launcher == readline(second))
    success(second) || error("the second process failed")
elseif mode == "second"
    launcher, claim = make_launcher(String[], root, pwd())
    println(launcher)
    remove_launcher(launcher, claim)
elseif mode == "home"
    fixed_heap_addresses!()
    println(homedir() == joinpath(dirname(dirname(Sys.BINDIR)), "home"))
end
