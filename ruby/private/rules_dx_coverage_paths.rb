# frozen_string_literal: true

require "coverage"

module RulesDxCoveragePaths
  def self.moves
    @moves ||= {}
  end

  def self.moved(from, to)
    moves["#{File.realpath(from)}/"] = "#{to}/"
  end

  def self.original(file)
    from, to = moves.find { |prefix, _| file.start_with?(prefix) }
    from ? to + file.delete_prefix(from) : file
  end

  def result(...)
    warn "PROBE 0=#{$0} pwd=#{Dir.pwd} root=#{RulesDxRunfilesPaths::ROOT} env=#{ENV.values_at("RUNFILES_DIR", "TEST_SRCDIR", "TEST_WORKSPACE").inspect}"
    warn "PROBE keys=#{Coverage.peek_result.keys.grep(/conformance|rules_dx/).inspect} feat=#{$LOADED_FEATURES.grep(/greet/).inspect}"
    super.transform_keys { |file| RulesDxRunfilesPaths.runfile(RulesDxCoveragePaths.original(file)) }
  end
end

Coverage.singleton_class.prepend(RulesDxCoveragePaths)
