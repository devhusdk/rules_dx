# frozen_string_literal: true

require "minitest"

RSpec.describe "an example next to a loaded Minitest" do
  it "passes" do
    expect(Minitest::Runnable.runnables).not_to be_empty
  end
end
