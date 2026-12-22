module LockTypeDirty

using LazyJLLWrappers: LazyArtifactDir

next(dir::LazyArtifactDir) = dir + 1

end
