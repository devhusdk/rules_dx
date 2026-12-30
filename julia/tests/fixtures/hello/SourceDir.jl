module SourceDir

from_call() = read(joinpath(@__DIR__, "source_dir.txt"), String)

end
