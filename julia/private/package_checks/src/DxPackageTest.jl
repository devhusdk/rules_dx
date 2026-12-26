module DxPackageTest

using Aqua: Aqua
using ExplicitImports: test_explicit_imports
using Test: @testset

export check_package

function check_package(package::Module)
    return @testset "$package" begin
        Aqua.test_all(
            package;
            project_extras = false,
            deps_compat = (; check_extras = false),
        )
        test_explicit_imports(
            package;
            all_explicit_imports_are_public = false,
            all_qualified_accesses_are_public = false,
            no_self_qualified_accesses = false,
        )
    end
end

end
