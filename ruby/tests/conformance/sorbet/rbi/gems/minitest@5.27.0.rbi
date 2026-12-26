# typed: true

module Minitest
  def self.run(args, options); end
end

class Minitest::Runnable; end

class Minitest::Test < ::Minitest::Runnable; end
