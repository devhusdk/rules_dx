# frozen_string_literal: true

module RulesDxRunfilesPaths
  PLAIN_FILE = File.clone
  PLAIN_KERNEL = Kernel.clone

  def self.runfiles_of_cached_test
    sources, workspace = ENV.values_at("TEST_SRCDIR", "TEST_WORKSPACE")
    return if sources.nil? || workspace.nil? || ENV.key?("BUILD_WORKSPACE_DIRECTORY")

    root = File.join(sources, workspace)
    "#{File.realpath(root)}/" if File.directory?(root)
  end

  ROOT = runfiles_of_cached_test.to_s.b.freeze
  INTERPRETER = "#{RbConfig::TOPDIR}/".b.freeze

  def self.link_roots
    return [] if ROOT.empty?

    sources, workspace = ENV.values_at("TEST_SRCDIR", "TEST_WORKSPACE")
    sources = "#{File.realpath(sources)}/".b
    [[ROOT, Dir.children(ROOT)], [sources, Dir.children(sources) - [workspace]]].map do |prefix, names|
      [prefix, names.to_h { |name| [name.b, true] }]
    end
  end

  LINK_ROOTS = Ractor.make_shareable(link_roots)

  def self.preload_in_child_rubies(file)
    path = File.expand_path(file)
    preload = "-r#{path}" unless path.match?(/\s/)
    ENV["RUBYOPT"] = ENV.fetch("RUBYOPT").sub(/-r\S*#{Regexp.escape(File.basename(path))}/) { preload }
  end

  def self.runfile(real)
    bytes = real.b
    return real if bytes.start_with?(ROOT, INTERPRETER)

    parts = bytes.split("/")
    LINK_ROOTS.each do |prefix, names|
      parts.each_index do |start|
        next unless names.key?(parts[start])

        link = prefix + parts.drop(start).join("/")
        return link.force_encoding(real.encoding) if PLAIN_FILE.identical?(link, real)
      end
    end
    real
  end

  def self.dir(location)
    path = location && (location.absolute_path || location.path)
    PLAIN_FILE.dirname(runfile(path)) unless path.nil? || path.start_with?("(eval")
  end

  module Files
    def realpath(...)
      RulesDxRunfilesPaths.runfile(PLAIN_FILE.realpath(...))
    end

    def realdirpath(...)
      RulesDxRunfilesPaths.runfile(PLAIN_FILE.realdirpath(...))
    end
  end

  module Sources
    def __dir__
      RulesDxRunfilesPaths.dir(caller_locations(1, 1)&.first)
    end

    def require_relative(path)
      dir = RulesDxRunfilesPaths.dir(caller_locations(1, 1)&.first)
      raise LoadError, "cannot infer basepath" unless dir

      PLAIN_KERNEL.require_relative(PLAIN_FILE.absolute_path(path, dir))
    end
  end

  def self.replace_methods(owner, replacements)
    replacements.instance_methods.each do |name|
      owner.alias_method(name, name)
      owner.define_method(name, replacements.instance_method(name))
    end
  end

  def self.install
    replace_methods(File.singleton_class, Files)
    replace_methods(Kernel.singleton_class, Sources)
    replace_methods(Kernel, Sources)
    Kernel.module_eval { private(*Sources.instance_methods) }
  end
end

RulesDxRunfilesPaths.preload_in_child_rubies(__FILE__)
RulesDxRunfilesPaths.install unless RulesDxRunfilesPaths::ROOT.empty?
