module DataDir

const DIRECTORY = @__DIR__

from_call() = read(joinpath(@__DIR__, "data_dir.txt"), String)

from_constant() = read(joinpath(DIRECTORY, "data_dir.txt"), String)

end
