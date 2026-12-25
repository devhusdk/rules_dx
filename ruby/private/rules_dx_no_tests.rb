# frozen_string_literal: true

module RulesDxEmptyTest
  def self.watch
    return if File.basename($PROGRAM_NAME, ".*") == "bundle"

    ENV["RUBYOPT"] = ENV.fetch("RUBYOPT").sub(/-r\S*#{Regexp.escape(File.basename(__FILE__))}/, "").strip
    test_process = Process.pid
    at_exit { fail_when_empty if Process.pid == test_process && passed? }
  end

  def self.passed?
    $!.nil? || ($!.is_a?(SystemExit) && $!.success?)
  end

  def self.fail_when_empty
    target = ENV.fetch("TEST_TARGET")
    begin
      empty = empty?
    rescue StandardError => e
      abort "#{target}: rules_dx cannot read the tests that RSpec or Minitest registered: #{e.class}: #{e.message}"
    end
    abort "#{target} contains no tests. Add one, or remove the target." if empty
  end

  def self.empty?
    rspec = defined?(RSpec::Core::World)
    minitest = defined?(Minitest::Test)
    return false unless rspec || minitest

    !(rspec && rspec_example?) && !(minitest && minitest_method?)
  end

  def self.rspec_example?
    groups = RSpec.world.example_groups.flat_map(&:descendants) | RSpec.world.filtered_examples.keys
    groups.any? { |group| group.examples.any? }
  end

  def self.minitest_method?
    prefixes = { Minitest::Runnable => /^test_/, Minitest::Test => /^test_/ }
    prefixes[Minitest::Benchmark] = /^bench_/ if defined?(Minitest::Benchmark)
    prefixes.transform_keys!(&:singleton_class)
    Minitest::Runnable.runnables.any? do |suite|
      prefix = prefixes[suite.method(:runnable_methods).owner]
      prefix.nil? || suite.public_instance_methods.grep(prefix).any?
    end
  end
end

RulesDxEmptyTest.watch
