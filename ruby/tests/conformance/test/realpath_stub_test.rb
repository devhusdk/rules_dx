# frozen_string_literal: true

require "minitest/autorun"
require "minitest/mock"
require "pathname"

class RealpathStubTest < Minitest::Test
  def test_realpath_works_during_and_after_a_stub
    [nil, "/fake", Pathname("/fake")].each do |value|
      File.stub(:realpath, value) { assert_same(value, File.realpath("/")) }
      assert_equal("/", File.realpath("/"))
    end
  end
end
