# frozen_string_literal: true

require_relative "../spec_helper"

RSpec.describe Greeter do
  it "greets the world" do
    expect(Greeter.greet("world")).to eq("hello world")
  end
end
