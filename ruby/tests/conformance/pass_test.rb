require File.expand_path("greet", File.dirname($0))

exit 1 unless greet("world") == "hello world"
