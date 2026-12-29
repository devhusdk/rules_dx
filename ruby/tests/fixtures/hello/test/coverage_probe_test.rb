# frozen_string_literal: true

require "rbconfig"

HELLO_SF = "ruby/tests/fixtures/hello/hello.rb".freeze

# LCOV_EXCL_START - reason: failure path of the probe, issue: 3954
def probe_fail(message)
  warn "FAIL: #{message}"
  exit 1
end
# LCOV_EXCL_STOP - reason: end failure path, issue: 3954

def hello_record(lcov)
  lcov.split("end_of_record").find do |record|
    record.lines.any? { |line| line.chomp == "SF:#{HELLO_SF}" }
  end
end

def probe_coverage(name)
  dir = File.join(ENV.fetch("TEST_TMPDIR"), File.basename(name))
  Dir.mkdir(dir)
  child = File.expand_path(name, File.dirname(__FILE__))
  ok = system({ "COVERAGE_DIR" => dir }, RbConfig.ruby, child)
  probe_fail("child '#{child}' exited #{$?.inspect}") unless ok # LCOV_EXCL_LINE - reason: failure path, issue: 3954
  lcov = Dir.glob("*.dat", base: dir).map { |report| File.read(File.join(dir, report)) }.join
  record = hello_record(lcov)
  probe_fail("no SF:#{HELLO_SF} in child LCOV:\n#{lcov}") if record.nil? # LCOV_EXCL_LINE - reason: failure path, issue: 3954
  sf = record.lines.find { |line| line.start_with?("SF:") }.chomp
  hit = record.lines.any? { |line| line.start_with?("DA:") && line.split(",")[1].to_i.positive? }
  probe_fail("#{sf} has no hit DA line:\n#{record}") unless hit # LCOV_EXCL_LINE - reason: failure path, issue: 3954
  puts "PASS: #{sf}"
end

if ENV["COVERAGE"] == "1"
  %w[hello_test.rb ../hello_from_root.rb].each { |name| probe_coverage(name) }
else
  # LCOV_EXCL_START - reason: runs only outside coverage, issue: 3954
  probe_fail("SimpleCov loaded outside coverage") if defined?(SimpleCov)
  puts "PASS: no coverage"
  # LCOV_EXCL_STOP - reason: end outside-coverage branch, issue: 3954
end
