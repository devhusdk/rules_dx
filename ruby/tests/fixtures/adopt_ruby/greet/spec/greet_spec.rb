# frozen_string_literal: true

require "rspec"
require_relative "../greet"

RSpec.describe Greet do
  it "greets the world" do
    expect(Greet.hello("world")).to eq("hello world")
  end
end
