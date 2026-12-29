# frozen_string_literal: true

require "fileutils"
require "minitest"
require "rails/all"

source = File.expand_path(ENV.fetch("DX_RAILS_ROOT"))
app = File.join(ENV.fetch("TEST_TMPDIR"), "app")
Dir.glob("**/*", File::FNM_DOTMATCH, base: source).each do |name|
  from = File.join(source, name)
  next if File.directory?(from)

  to = File.join(app, name)
  FileUtils.mkdir_p(File.dirname(to))
  IO.copy_stream(from, to)
end
if defined?(RulesDxCoveragePaths)
  RulesDxCoveragePaths.moved(app, source)
  ENV["PARALLEL_WORKERS"] = "1"
end
Dir.chdir(app)
if File.exist?("config/database.yml") && Dir["db/{,*_}{schema.rb,structure.sql}"].any?
  ARGV.replace(["db:test:prepare"])
  load File.expand_path("bin/rails")
  ARGV.clear
end

$LOAD_PATH.unshift(File.join(app, "test"))
Dir[File.join(app, "test/**/*_test.rb")].reject { |file| file.start_with?(File.join(app, "test/system/")) }
                                        .each { |file| require file }
