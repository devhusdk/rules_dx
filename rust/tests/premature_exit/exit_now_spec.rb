# frozen_string_literal: true

RSpec.describe "a suite" do
  it "exits" do
    exit!(0) if ENV.key?("EXIT_EARLY")
  end
end
