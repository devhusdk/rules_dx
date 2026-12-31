# frozen_string_literal: true

require "json"
require "rubocop"
require "stringio"

# Why: rubocop-sorbet requires this autoloaded cop by another path, and a second load prints warnings.
RuboCop::Cop::Style.const_get(:MutableConstant)

module DxRubocopServer
  SERVE = "--dx-serve"
  PLUGINS = %w[minitest performance rspec sorbet].to_h do |name|
    [{ "rspec" => "RSpec" }.fetch(name, name.capitalize), "rubocop-#{name}"]
  end.freeze

  def self.config_path(argv)
    given = argv.index("--config")
    given ? argv[given + 1] : RuboCop::ConfigFinder.find_config_path(Dir.pwd)
  end

  def self.parsed(path)
    RuboCop::ConfigLoader.load_yaml_configuration(path)
  rescue StandardError
    {}
  end

  def self.chain(path, seen = {})
    return [] if seen.key?(path) || !File.file?(path)

    hash = parsed(seen[path] = path)
    parents = Array(hash["inherit_from"]).map { |parent| File.expand_path(parent.to_s, File.dirname(path)) }
    [hash, *parents.flat_map { |parent| chain(parent, seen) }]
  end

  def self.with_named_plugins(argv)
    configs = chain(File.expand_path(config_path(argv)))
    declared = configs.flat_map { |hash| Array(hash["plugins"]) + Array(hash["require"]) }
    departments = configs.flat_map(&:keys).map { |key| key.to_s.split("/").first }
    named = PLUGINS.values_at(*departments.uniq).compact - declared.grep(String)
    named.flat_map { |plugin| ["--plugin", plugin] } + argv
  end

  def self.run(argv)
    RuboCop::CLI.new.run(with_named_plugins(argv))
  end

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
    captured { run(request.fetch("argv")) }
  ensure
    Dir.chdir(home)
  end

  def self.send_all(replies, data)
    data = data.byteslice(replies.syswrite(data)..) until data.empty?
  end

  def self.serve(requests, replies)
    launched = ENV.to_h
    first = nil
    requests.each_line do |line|
      request = JSON.parse(line)
      ENV.replace(launched.merge(request.fetch("env", {})))
      code, out, err = answer(request)
      first ||= loaded
      break send_all(replies, "spawn\n") unless first == loaded

      send_all(replies, "ran #{code} #{out.bytesize} #{err.bytesize}\n#{out.b}#{err.b}".b)
    end
  end

  def self.main(argv)
    return run(argv) unless argv.first == SERVE

    replies = $stdout.dup.binmode
    $stdout.reopen($stderr)
    serve($stdin, replies)
    0
  end
end

exit DxRubocopServer.main(ARGV)
