# frozen_string_literal: true

module RulesDxEmptyTest
  def self.watch
    return if File.basename($PROGRAM_NAME, ".*") == "bundle"

    ENV["RUBYOPT"] = ENV.fetch("RUBYOPT").sub(/-r\S*#{Regexp.escape(File.basename(__FILE__))}/, "").strip
    test_process = Process.pid
    premature_exit_file = create_premature_exit_file if File.basename($PROGRAM_NAME, ".*") == "rspec"
    watch_minitest_run
    at_exit do
      if Process.pid == test_process
        File.delete(premature_exit_file) if premature_exit_file
        fail_when_unfinished if passed?
      end
    end
  end

  def self.create_premature_exit_file
    ENV.delete("TEST_PREMATURE_EXIT_FILE")&.tap { |file| File.write(file, "") }
  end

  def self.watch_minitest_run
    name = Module.instance_method(:name)
    TracePoint.new(:end) do |trace|
      next unless name.bind_call(trace.self) == "Minitest" && trace.self.respond_to?(:run)

      trace.disable
      trace.self.singleton_class.prepend(MinitestRun)
    end.enable
  end

  module MinitestRun
    def run(...)
      test_process = Process.pid
      premature_exit_file = RulesDxEmptyTest.create_premature_exit_file
      super
    ensure
      File.delete(premature_exit_file) if premature_exit_file && Process.pid == test_process
    end
  end

  def self.passed?
    $!.nil? || ($!.is_a?(SystemExit) && $!.success?)
  end

  def self.fail_when_unfinished
    target = ENV.fetch("TEST_TARGET")
    begin
      empty = empty?
      unfinished = unfinished?
    rescue StandardError => e
      abort "#{target}: rules_dx cannot read the tests that RSpec or Minitest registered: #{e.class}: #{e.message}"
    end
    abort "#{target} contains no tests. Add one, or remove the target." if empty
    abort "#{target}: the process ended before every example had run. Remove the call of exit." if unfinished
  end

  def self.unfinished?
    return false unless defined?(RSpec::Core::World)

    RSpec.world.filtered_examples.values.flatten.any? { |example| example.execution_result.status.nil? }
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
