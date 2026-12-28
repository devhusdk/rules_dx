# frozen_string_literal: true

RSpec.describe "a suite" do
  it "fails" do
    expect(ENV.fetch("EXIT_EARLY", nil)).to be_nil
  end

  it "exits" do
    exit(0) if ENV.key?("EXIT_EARLY")
    expect(ENV.fetch("EXIT_EARLY", nil)).to be_nil
  end
end
