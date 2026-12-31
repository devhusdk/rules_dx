using CoverageTools: CoverageTools, FileCoverage, LCOV, process_file

function read_config(path)
    config = Dict("workspace" => "", "upstream" => "", "source" => String[])
    for line in eachline(path)
        isempty(line) && continue
        key, value = split(line, '\t'; limit = 2)
        if key == "source"
            push!(config["source"], value)
        else
            config[key] = value
        end
    end
    return config
end

function manifest_entry(line::AbstractString)
    startswith(line, ' ') || return split(line, ' '; limit = 2)
    key, value = split(line[2:end], ' '; limit = 2)
    unescape(text) = replace(text, "\\s" => " ", "\\n" => "\n", "\\b" => "\\")
    return [unescape(key), unescape(value)]
end

function manifest_path()
    path = get(ENV, "RUNFILES_MANIFEST_FILE", "")
    isempty(path) || return path
    dir = get(ENV, "RUNFILES_DIR", "")
    isempty(dir) && return ""
    return joinpath(dir, "MANIFEST")
end

function rlocation(key)
    dir = get(ENV, "RUNFILES_DIR", "")
    if !isempty(dir)
        path = joinpath(dir, key)
        ispath(path) && return path
    end
    manifest = manifest_path()
    isfile(manifest) || return nothing
    for line in eachline(manifest)
        entry = manifest_entry(rstrip(line, '\r'))
        length(entry) == 2 && entry[1] == key && return entry[2]
    end
    return nothing
end

function source_copies(key)
    copies = String[]
    file = rlocation(key)
    file === nothing || push!(copies, file)
    tmp = get(ENV, "TEST_TMPDIR", "")
    if isdir(tmp)
        suffix = "/$key"
        for (root, _, files) in walkdir(tmp)
            for name in files
                path = joinpath(root, name)
                endswith(replace(path, '\\' => '/'), suffix) && push!(copies, path)
            end
        end
    end
    # Why: CoverageTools finds .cov files by comparing whole paths, so `/` for `\` on Windows finds none.
    return unique(map(normpath, filter(isfile, copies)))
end

function lcov_records(workspace, sources)
    records = FileCoverage[]
    for source in sources
        copies = source_copies("$workspace/$source")
        isempty(copies) && error("instrumented source not in runfiles: $source")
        found = [process_file(file) for file in copies]
        counts = reduce(
            CoverageTools.merge_coverage_counts,
            [record.coverage for record in found],
        )
        any(count -> count !== nothing && count > 0, counts) || println(
            stderr,
            "dx julia coverage: no hits for $source in $(join(copies, ", "))",
        )
        push!(records, FileCoverage(source, found[1].source, counts))
    end
    return records
end

function main()
    config_key = ENV["DX_JULIA_COVERAGE_CONFIG"]
    config_path = rlocation(config_key)
    config_path === nothing && error("not in runfiles: $config_key")
    config = read_config(config_path)
    upstream = rlocation(config["upstream"])
    upstream === nothing && error("not in runfiles: $(config["upstream"])")
    process = run(ignorestatus(`$upstream $ARGS`))
    if haskey(ENV, "COVERAGE_DIR")
        records = lcov_records(config["workspace"], config["source"])
        LCOV.writefile(joinpath(ENV["COVERAGE_DIR"], "julia.dat"), records)
    end
    exit(process.termsignal == 0 ? process.exitcode : 128 + process.termsignal)
end

main()
