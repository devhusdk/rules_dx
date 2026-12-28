# frozen_string_literal: true

require File.expand_path("rules_dx_runfiles_paths.rb", File.dirname(__FILE__))

module RulesDxStrictWarnings
  LOCATION = /\A(?<path>.+?):\d+: warning: /.freeze
  MAIN_REPO = File.join(ENV.fetch("TEST_SRCDIR", ""), ENV.fetch("TEST_WORKSPACE", "")).freeze

  def self.preload_in_child_rubies
    RulesDxRunfilesPaths.preload_in_child_rubies(__FILE__)
    dirs = ENV.fetch("RUBYLIB", "").split(File::PATH_SEPARATOR).map { |dir| File.expand_path(dir) }
    ENV["RUBYLIB"] = dirs.join(File::PATH_SEPARATOR)
  end

  def self.project_files
    @project_files ||= Dir.glob("**/*.rb", base: MAIN_REPO).map { |file| File.realpath(file, MAIN_REPO) }
  end

  def self.project_file?(path)
    File.file?(path) && project_files.include?(File.realpath(path))
  end

  def warn(message, **options)
    location = LOCATION.match(message)
    raise message.chomp if location && RulesDxStrictWarnings.project_file?(location[:path])

    super
  end
end

RulesDxStrictWarnings.preload_in_child_rubies
%i[deprecated experimental performance].each { |category| Warning[category] = true }
Warning.singleton_class.prepend(RulesDxStrictWarnings) if ENV.key?("TEST_SRCDIR") && ENV.key?("TEST_WORKSPACE")
