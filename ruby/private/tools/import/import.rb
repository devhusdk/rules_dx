# frozen_string_literal: true

require "bundler"
require "json"

RUBYGEMS = %r{\Ahttps?://(?:www\.)?rubygems\.org/?\z}.freeze

class GemfileReader < Bundler::Dsl
  attr_reader :lines, :unmoved

  def initialize(file)
    super()
    @file = file
    @lines = {}
    @unmoved = []
  end

  def plugin(name, *_args)
    leave("plugin #{name}", "Bundler does not install the gems, so the plugin does nothing here")
  end

  def ruby(*requirements)
    leave("ruby #{requirements.map(&:to_s).join(", ")}", "rules_dx builds with the Ruby that it pins")
  end

  def leave(what, following, at = line)
    @unmoved << { line: at, what: what, next: following }
  end

  def line
    caller_locations.find { |frame| File.expand_path(frame.path) == @file }&.lineno
  end

  def packages
    sources.global_rubygems_source.remotes.each do |remote|
      leave("source #{shown(remote)}", "dx takes gems from rubygems.org only", nil) unless RUBYGEMS.match?(remote.to_s)
    end
    listed = dependencies.flat_map { |dependency| found(dependency) }
    listed.uniq { |package| package[:name] }
  end

  private

  def add_dependency(name, *args)
    @lines[name] ||= line
    super
  end

  def sources
    @sources
  end

  def shown(uri)
    uri.to_s.sub(%r{//[^/@]*@}, "//")
  end

  def found(dependency)
    source = dependency.source
    case source
    when Bundler::Source::Git
      left(dependency, "git #{shown(source.uri)}", "add it from rubygems.org, or write a Bazel rule for it")
    when Bundler::Source::Path
      behind(dependency, source)
    when Bundler::Source::Rubygems
      remote = source.remotes.find { |candidate| !RUBYGEMS.match?(candidate.to_s) }
      return [package(dependency)] unless remote

      left(dependency, shown(remote), "dx takes gems from rubygems.org only")
    else
      [package(dependency)]
    end
  end

  def left(dependency, from, following)
    leave("gem #{dependency.name} from #{from}", following, @lines[dependency.name])
    []
  end

  def behind(dependency, source)
    unless @gemspecs.any? { |spec| spec.name == dependency.name }
      left(dependency, source.path, "depend on the Bazel target of that folder")
    end
    local = dependencies.filter_map { |other| other.name if other.source.is_a?(Bundler::Source::Path) }
    specs = source.specs.select { |spec| spec.name == dependency.name }
    needed = specs.flat_map(&:runtime_dependencies).reject { |other| local.include?(other.name) }
    needed.map { |other| record(other, dependency.groups, @lines[dependency.name], []) }
  end

  def package(dependency)
    options = []
    names = dependency.autorequire
    options << "require: #{written(names)}" if names && names != [true]
    options << "platforms: #{dependency.platforms.inspect}" unless dependency.platforms.empty?
    record(dependency, dependency.groups, @lines[dependency.name], options)
  end

  def written(names)
    return "false" if names.empty?

    names.one? ? names.first.to_s.dump : "[#{names.map { |name| name.to_s.dump }.join(", ")}]"
  end

  def record(dependency, groups, line, options)
    requirement = dependency.requirement
    {
      name: dependency.name,
      requirement: requirement.none? ? "" : requirement.as_list.sort.join(", "),
      groups: groups == [:default] ? [] : groups.map(&:to_s).sort,
      options: options,
      line: line
    }
  end
end

file, out = ARGV
reader = GemfileReader.new(File.expand_path(file))
reader.eval_gemfile(Pathname.new(file))
packages = reader.packages
File.write(out, JSON.generate({ packages: packages, unmoved: reader.unmoved }))
