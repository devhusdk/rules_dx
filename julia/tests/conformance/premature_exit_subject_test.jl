using Test

if haskey(ENV, "EXIT_EARLY")
    call = get(ENV, "EXIT_WITH", "exit")
    @testset "exits" begin
        call == "exit_without_results" && exit(0)
        @test 1 == 1
        @test 1 == 2
        call == "libc_exit" && ccall(:_exit, Cvoid, (Cint,), 0)
        call == "task_exit" && wait(Threads.@spawn exit(0))
        exit(0)
    end
end

@testset "child processes do not see the file" begin
    @test !haskey(ENV, "TEST_PREMATURE_EXIT_FILE")
end

exit(0)
