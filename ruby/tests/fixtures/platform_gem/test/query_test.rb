# frozen_string_literal: true

require "minitest/autorun"
require "sqlite3"

class QueryTest < Minitest::Test
  def test_the_extension_of_the_locked_gem_answers_a_query
    assert_equal [[3]], SQLite3::Database.new(":memory:").execute("select 1 + 2")
  end
end
