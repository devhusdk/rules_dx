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
    abort "#{ENV.fetch('TEST_TARGET')} contains no tests. Add one, or remove the target." if empty?
  end

  def self.empty?
    rspec = defined?(RSpec::Core::World)
    minitest = defined?(Minitest::Test)
    return false unless rspec || minitest

    !(rspec && rspec_example?) && !(minitest && minitest_method?)
  rescue StandardError
    false
  end

  def self.rspec_example?
    groups = RSpec.world.example_groups.flat_map(&:descendants) | RSpec.world.filtered_examples.keys
    groups.any? { |group| group.examples.any? }
  end

  def self.minitest_method?
    framework = [Minitest::Runnable, Minitest::Test].map(&:singleton_class)
    Minitest::Runnable.runnables.any? do |suite|
      !framework.include?(suite.method(:runnable_methods).owner) || suite.public_instance_methods.grep(/^test_/).any?
    end
  end
end

RulesDxEmptyTest.watch
