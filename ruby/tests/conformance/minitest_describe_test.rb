# frozen_string_literal: true

require "minitest/autorun"

describe "a Minitest spec" do
  it "passes" do
    _(1 + 1).must_equal 2
  end
end
