require "yaml"

module Shelf
  def self.books
    YAML.safe_load_file(File.join(__dir__, "shelf/data/books.yml"))
  end

  def self.motto
    File.read("#{__dir__}/motto.txt")
  end

  def self.absent
    File.read(File.join(__dir__, "absent.txt"))
  end
end
