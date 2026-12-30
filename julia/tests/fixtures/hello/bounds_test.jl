using Test: @test_throws

past_end(values) = @inbounds values[length(values)+1]

@test_throws BoundsError past_end([1, 2, 3])
