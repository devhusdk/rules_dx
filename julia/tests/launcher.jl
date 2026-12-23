common, root = ARGS
include(common)

for args in (String[], ["--sysimage=sys.so"])
    println(make_launcher(args, root, pwd()))
end
