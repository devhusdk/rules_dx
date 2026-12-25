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
    registered = [rspec_examples, minitest_methods].compact
    return if registered.empty? || registered.any?(&:any?)

    abort "#{ENV.fetch('TEST_TARGET')} contains no tests. Add one, or remove the target."
  end

  def self.rspec_examples
    return unless defined?(RSpec::Core::World)

    (RSpec.world.example_groups.flat_map(&:descendants) | RSpec.world.filtered_examples.keys).flat_map(&:examples)
  end

  def self.minitest_methods
    Minitest::Runnable.runnables.flat_map(&:runnable_methods) if defined?(Minitest::Runnable)
  end
end

RulesDxEmptyTest.watch
