# frozen_string_literal: true

NAMES = [].freeze

RSpec.describe "a group whose examples come from an empty list" do
  NAMES.each do |name|
    it("handles #{name}") { expect(name).not_to be_empty }
  end
end
