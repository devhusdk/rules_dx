# frozen_string_literal: true

RSpec.describe "an RSpec without the list of filtered examples" do
  it "passes" do
    expect(RSpec.world).to respond_to(:filtered_examples)
  end
end

at_exit { RSpec::Core::World.undef_method(:filtered_examples) }
