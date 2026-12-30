# frozen_string_literal: true

require "json"
require "rubocop"
require "stringio"

STDERR.sync = true
STDERR.puts "trace boot #{ARGV.inspect} #{Dir.pwd}"

module DxRubocopServer
  SERVE = "--dx-serve"

  def self.forget
    RuboCop::ConfigLoader.clear_options
    RuboCop::ConfigLoader.default_configuration = nil
    RuboCop::ConfigFinder.project_root = nil
    RuboCop::PathUtil.reset_pwd
  end

  def self.loaded
    plugins = RuboCop::ConfigLoader.loaded_plugins.map { |plugin| plugin.about.name }
    [plugins.sort, RuboCop::ConfigLoader.loaded_features.map(&:to_s).sort]
  end

  def self.captured
    out = StringIO.new
    err = StringIO.new
    previous = [$stdout, $stderr]
    $stdout = out
    $stderr = err
    [yield, out.string, err.string]
  ensure
    $stdout, $stderr = previous
  end

  def self.answer(request)
    home = Dir.pwd
    Dir.chdir(request.fetch("cwd"))
    forget
    captured { RuboCop::CLI.new.run(request.fetch("argv")) }
  ensure
    Dir.chdir(home)
  end

  def self.send_all(replies, data)
    data = data.byteslice(replies.syswrite(data)..) until data.empty?
  end

  def self.serve(requests, replies)
    launched = ENV.to_h
    first = nil
    STDERR.puts "trace serving"
    requests.each_line do |line|
      STDERR.puts "trace got #{line.bytesize}"
      request = JSON.parse(line)
      ENV.replace(launched.merge(request.fetch("env", {})))
      code, out, err = answer(request)
      STDERR.puts "trace answered #{code} #{out.bytesize} #{err.bytesize}"
      first ||= loaded
      break send_all(replies, "spawn\n") unless first == loaded

      send_all(replies, "ran #{code} #{out.bytesize} #{err.bytesize}\n#{out.b}#{err.b}".b)
      STDERR.puts "trace written"
    end
  end

  def self.main(argv)
    return RuboCop::CLI.new.run(argv) unless argv.first == SERVE

    replies = $stdout.dup.binmode
    replies.sync = true
    $stdout.reopen($stderr)
    STDERR.puts "trace fds replies=#{replies.fileno} #{replies.stat.ftype} stdout=#{$stdout.fileno} #{$stdout.stat.ftype}"
    serve($stdin, replies)
    0
  end
end

exit DxRubocopServer.main(ARGV)
