# frozen_string_literal: true

require "geometry"

RSpec.describe Geometry::Rectangle do
  it "has an area" do
    expect(described_class.new(2, 5).area).to eq("10 m2")
  end
end
