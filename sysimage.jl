Sys.__init__(); Base.reinit_stdio(); Base.init_depot_path(); Base.init_load_path(); Base.init_active_project()
copy!(LOAD_PATH, ["@stdlib"]); Base.require(Main, :TOML)
empty!(Core.ARGS); empty!(Base.ARGS); empty!(LOAD_PATH); empty!(DEPOT_PATH); empty!(Base.TOML_CACHE.d)
Base.TOML.reinit!(Base.TOML_CACHE.p, ""); Base.ACTIVE_PROJECT[] = nothing
@eval Base PROGRAM_FILE = ""
@eval Sys begin; BINDIR = ""; STDLIB = ""; end
