# frozen_string_literal: true

# Why: a child Ruby inherits RUBYLIB and may start in another directory.
ENV["RUBYLIB"] = ENV.fetch("RUBYLIB").split(File::PATH_SEPARATOR).map { |dir| File.expand_path(dir) }.join(File::PATH_SEPARATOR)

module RulesDxStrictWarnings
  LOCATION = /\A(?<path>.+?):\d+: warning: /
  MAIN_REPO = File.join(ENV.fetch("TEST_SRCDIR"), ENV.fetch("TEST_WORKSPACE")).freeze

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

%i[deprecated experimental performance].each { |category| Warning[category] = true }
Warning.singleton_class.prepend(RulesDxStrictWarnings)
