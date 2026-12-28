# frozen_string_literal: true

root = File.dirname(caller_locations(0, 1).first.absolute_path)
load File.join(root, "hello.rb")
