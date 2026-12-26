using Runfiles: rlocation
using Test: @test, @testset

function load_common()
    loaded = Module()
    Base.include(loaded, something(rlocation(ENV["DX_RULES_JULIA_COMMON"])))
    return loaded
end

common = load_common()

function may_link(dir)
    try
        symlink(joinpath(dir, "absent"), joinpath(dir, "probe"))
        return true
    catch
        return false
    end
end

@testset "a tree links the files and directories it keeps" begin
    work = mktempdir(ENV["TEST_TMPDIR"])
    file = joinpath(work, "Foo.jl")
    write(file, "foo")
    dir = mkpath(joinpath(work, "stdlib", "Bar"))
    write(joinpath(dir, "Bar.jl"), "bar")
    manifest = joinpath(work, "MANIFEST")
    write(
        manifest,
        """
        r/src/Foo.jl $file
        r/stdlib $(dirname(dir))
        r/src/Other.jl $file
        r/src/Absent.jl $(joinpath(work, "Absent.jl"))
        """,
    )
    root = joinpath(work, "tree")
    installed = common.install_tree(manifest, root; keep = !=("r/src/Other.jl"))
    @test installed ==
          Dict("r/src/Foo.jl" => abspath(file), "r/stdlib" => abspath(dirname(dir)))
    @test readdir(joinpath(root, "r", "src")) == ["Foo.jl"]
    @test read(joinpath(root, "r", "src", "Foo.jl"), String) == "foo"
    @test read(joinpath(root, "r", "stdlib", "Bar", "Bar.jl"), String) == "bar"
    linked = may_link(work)
    @test islink(joinpath(root, "r", "src", "Foo.jl")) == linked
    @test islink(joinpath(root, "r", "stdlib")) || !linked
    rm(root; recursive = true)
    @test isfile(file) && isfile(joinpath(dir, "Bar.jl"))
end
