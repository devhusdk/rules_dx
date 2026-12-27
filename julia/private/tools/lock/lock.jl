import Pkg

include(ARGS[1])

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

function main(dir, mode, packages)
    resolve(dir, mode, packages)
    found = parse_manifest_toml(joinpath(dir, "Manifest.toml"))
    generate_bazel_lockfile(found, joinpath(dir, "Manifest.bazel.json"))
    return
end

main(ARGS[2], ARGS[3], ARGS[4:end])
