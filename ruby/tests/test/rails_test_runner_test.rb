# frozen_string_literal: true

require "fileutils"
require "minitest/autorun"
require "rbconfig"

class RailsTestRunnerTest < Minitest::Test
  CASES = {
    "a new app without a schema" => [[], nil],
    "a Ruby schema" => [["db/schema.rb"], "db:test:prepare"],
    "a SQL schema" => [["db/structure.sql"], "db:test:prepare"],
    "the schema of a second database" => [["db/queue_schema.rb"], "db:test:prepare"],
  }.freeze

  def test_the_test_database_is_prepared_only_from_a_schema
    CASES.each_with_index do |(name, (schemas, task)), index|
      root = File.join(ENV.fetch("TEST_TMPDIR"), index.to_s)
      app = File.join(root, "source")
      write(app, "config/database.yml", "")
      write(app, "bin/rails", "File.write(ENV.fetch('MARKER'), ARGV.join(' '))\n")
      write(app, "test/a_test.rb", "File.write(ENV.fetch('MARKER') + '.ran', '')\n")
      schemas.each { |schema| write(app, schema, "") }
      write(root, "stub/rails/all.rb", "")
      marker = File.join(root, "marker")
      env = { "DX_RAILS_ROOT" => app, "MARKER" => marker, "TEST_TMPDIR" => root }

      assert system(env, RbConfig.ruby, "-I", File.join(root, "stub"), File.expand_path(ENV.fetch("RUNNER"))), name
      assert_equal [task, true], [(File.read(marker) if File.exist?(marker)), File.exist?("#{marker}.ran")], name
    end
  end

  def test_coverage_counts_the_copied_app_as_its_source_and_runs_in_one_process
    root = File.join(ENV.fetch("TEST_TMPDIR"), "coverage")
    app = File.join(root, "source")
    write(app, "app/greeting.rb", "def greet = 1\n")
    write(app, "test/a_test.rb", "require_relative '../app/greeting'\n")
    write(root, "stub/rails/all.rb", "")
    env = { "COVERAGE" => nil, "COVERAGE_DIR" => nil, "DX_RAILS_ROOT" => app, "RUBYOPT" => nil, "TEST_TMPDIR" => root }
    code = <<~RUBY
      require #{File.expand_path(ENV.fetch("RUNFILES_PATHS")).dump}
      require #{File.expand_path(ENV.fetch("COVERAGE_PATHS")).dump}
      Coverage.start(lines: true)
      load #{File.expand_path(ENV.fetch("RUNNER")).dump}
      puts ENV.fetch("PARALLEL_WORKERS"), Coverage.result.keys.grep(/greeting/)
    RUBY

    output = IO.popen(env, [RbConfig.ruby, "-I", File.join(root, "stub"), "-e", code], &:read)

    assert_equal ["1", File.join(app, "app/greeting.rb")], output.split
  end

  def test_an_app_without_tests_fails
    root = File.join(ENV.fetch("TEST_TMPDIR"), "empty")
    app = File.join(root, "source")
    write(app, "config/application.rb", "")
    write(root, "stub/rails/all.rb", "")
    env = {
      "DX_RAILS_ROOT" => app,
      "RUBYOPT" => "-r#{File.expand_path(ENV.fetch('NO_TESTS'))}",
      "TEST_TMPDIR" => root,
    }

    command = [env, RbConfig.ruby, "-I", File.join(root, "stub"), File.expand_path(ENV.fetch("RUNNER"))]
    output = IO.popen(command, err: %i[child out], &:read)

    refute Process.last_status.success?, output
    assert_match "contains no tests", output
  end

  private

  def write(root, path, text)
    file = File.join(root, path)
    FileUtils.mkdir_p(File.dirname(file))
    File.write(file, text)
  end
end
