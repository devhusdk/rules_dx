# frozen_string_literal: true

require_relative "../spec_helper"

RSpec.describe File do
  let(:runfile) { File.expand_path(__FILE__) }

  it "returns the value of a stub" do
    allow(described_class).to receive(:realpath).and_return(nil)
    expect(described_class.realpath(runfile)).to be_nil
  end

  it "calls the original for the paths a stub leaves out" do
    allow(described_class).to receive(:realpath).and_call_original
    allow(described_class).to receive(:realpath).with("fake").and_return("/fake")
    expect(described_class.realpath("fake")).to eq("/fake")
    expect(File.dirname(described_class.realpath(runfile))).to eq(__dir__)
  end

  it "does not call the other stubbed methods of File" do
    allow(described_class).to receive_messages(identical?: false, join: nil, dirname: nil, absolute_path: nil)
    expect(described_class.realpath(runfile)).to start_with(ENV.fetch("TEST_SRCDIR"))
  end

  it "restores realpath after a stub" do
    before = described_class.realpath(runfile)
    RSpec::Mocks.with_temporary_scope { allow(described_class).to receive(:realpath).and_return("/fake") }
    expect(described_class.realpath(runfile)).to eq(before)
  end
end
