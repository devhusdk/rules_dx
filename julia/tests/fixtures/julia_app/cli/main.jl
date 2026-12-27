import Runfiles
using Report: run_report

function main(args)
    digits = parse(Int, get(ENV, "JULIA_APP_DIGITS", "2"))
    path = if isempty(args)
        something(Runfiles.rlocation("_main/julia/tests/fixtures/julia_app/data/readings.csv"))
    else
        args[1]
    end
    return run_report(path, digits)
end

exit(main(ARGS))
