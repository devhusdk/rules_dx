# frozen_string_literal: true

RSpec.describe "a registered example" do
  it "is left out by the tag filter" do
    expect(self).to be_nil, "the filter ran the example"
  end
end
