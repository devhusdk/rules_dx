import Pkg

function load_generator(path)
    generator = Module(:Generator)
    Base.invokelatest(Base.include, generator, path)
    return generator
end

generated(generator, name, arguments...) =
    Base.invokelatest(Base.invokelatest(getglobal, generator, name), arguments...)

function outside_compat(project, manifest)
    return filter(collect(keys(project.deps))) do name
        entry = get(manifest, project.deps[name], nothing)
        return entry !== nothing &&
               entry.version !== nothing &&
               !(entry.version in Pkg.Operations.get_compat(project, name))
    end
end

function add_missing(dir)
    path = joinpath(dir, "Project.toml")
    original = read(path)
    project = Pkg.Types.read_project(path)
    manifest = Pkg.Types.read_manifest(joinpath(dir, "Manifest.toml"))
    missing_deps = filter(((_, uuid),) -> !haskey(manifest, uuid), collect(project.deps))
    if !isempty(manifest) && !isempty(missing_deps)
        Pkg.add([Pkg.PackageSpec(; name, uuid) for (name, uuid) in missing_deps])
        write(path, original)
    end
    return
end

function settle(dir)
    project = Pkg.Types.read_project(joinpath(dir, "Project.toml"))
    manifest = Pkg.Types.read_manifest(joinpath(dir, "Manifest.toml"))
    moved = outside_compat(project, manifest)
    if !isempty(moved)
        Pkg.update(moved)
    end
    add_missing(dir)
    Pkg.resolve()
    return
end

function test_dependencies(project)
    names = get(project.targets, "test", String[])
    listed = merge(project.weakdeps, project.extras)
    return filter(listed) do (name, uuid)
        return name in names && uuid != project.uuid
    end
end

function with_test_dependencies(run, dir)
    path = joinpath(dir, "Project.toml")
    project = Pkg.Types.read_project(path)
    tests = test_dependencies(project)
    if isempty(tests)
        run()
        return
    end
    original = read(path)
    merge!(project.deps, tests)
    filter!(((name, _),) -> !haskey(tests, name), project.weakdeps)
    Pkg.Types.write_project(project, path)
    run()
    write(path, original)
    keep_published_dependencies(path)
    return
end

function keep_published_dependencies(path)
    env = Pkg.Types.EnvCache(path)
    if env.pkg !== nothing
        entry = env.manifest[env.pkg.uuid]
        entry.deps = env.project.deps
        entry.weakdeps = env.project.weakdeps
    end
    Pkg.Operations.record_project_hash(env)
    Pkg.Types.write_manifest(env)
    return
end

function resolve(dir, mode, packages)
    Pkg.activate(dir)
    project = Pkg.Types.read_project(joinpath(dir, "Project.toml"))
    if all(Pkg.Types.is_stdlib, values(project.deps))
        Pkg.resolve()
        return
    end
    Pkg.Registry.add()
    settle(dir)
    if mode == "upgrade"
        isempty(packages) ? Pkg.update() : Pkg.update(packages)
    end
    return
end

function main(script, dir, mode, packages)
    generator = load_generator(script)
    with_test_dependencies(() -> resolve(dir, mode, packages), dir)
    found = generated(generator, :parse_manifest_toml, joinpath(dir, "Manifest.toml"))
    generated(
        generator,
        :generate_bazel_lockfile,
        found,
        joinpath(dir, "Manifest.bazel.json"),
    )
    return
end

main(ARGS[1], ARGS[2], ARGS[3], ARGS[4:end])
