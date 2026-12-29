use super::*;
use dx_manifest_testing::{Change::*, Edit, edits, reads, refuses, survives_broken_input};

const RAILS: &str = r#"source "https://rubygems.org"

ruby "3.4.1"

# Bundle edge Rails instead: gem "rails", github: "rails/rails", branch: "main"
gem "rails", "~> 8.0.1"
gem "sqlite3", ">= 2.1", "< 3"
gem "tzinfo-data", platforms: %i[ windows jruby ]
gem "bootsnap", require: false

group :development, :test do
  gem "debug", platforms: %i[ mri windows ], require: "debug/prelude"
  gem 'brakeman', require: false # security
end

group :development do
  gem "web-console"
end

group :test do
  gem "capybara",
    "3.40.0"
end
"#;

#[test]
fn reads_what_rails_writes() {
    reads(
        &Gemfile,
        RAILS,
        &[
            ("rails", "~> 8.0.1", "", &[], 6),
            ("sqlite3", ">= 2.1, < 3", "", &[], 7),
            (
                "tzinfo-data",
                "",
                "",
                &["platforms: %i[ windows jruby ]"],
                8,
            ),
            ("bootsnap", "", "", &["require: false"], 9),
            (
                "debug",
                "",
                "dev",
                &["platforms: %i[ mri windows ]", "require: \"debug/prelude\""],
                12,
            ),
            (
                "debug",
                "",
                "test",
                &["platforms: %i[ mri windows ]", "require: \"debug/prelude\""],
                12,
            ),
            ("brakeman", "", "dev", &["require: false"], 13),
            ("brakeman", "", "test", &["require: false"], 13),
            ("web-console", "", "dev", &[], 17),
            ("capybara", "3.40.0", "test", &[], 21),
        ],
    );
}

#[test]
fn reads_every_way_to_write_a_gem() {
    reads(
        &Gemfile,
        r#"source "https://rubygems.org"; gem("a", "1")
gem 'b', ['~> 1', '>= 1.2'], :group => :test, groups: [:default, "development"]
platforms :ruby do
  gem "c", :require => ["c/d"]
end
"#,
        &[
            ("a", "1", "", &[], 1),
            ("b", "~> 1, >= 1.2", "", &[], 2),
            ("b", "~> 1, >= 1.2", "dev", &[], 2),
            ("b", "~> 1, >= 1.2", "test", &[], 2),
            (
                "c",
                "",
                "",
                &["platforms :ruby", ":require => [\"c/d\"]"],
                4,
            ),
        ],
    );
}

#[test]
fn reads_sources_and_the_ruby_version() {
    let contents = parse("source 'https://a.example'\nruby '3.4.1', engine: 'jruby'\n").unwrap();
    assert_eq!(
        contents.sources,
        [Source {
            url: "https://a.example".to_owned(),
            line: 1
        }]
    );
    assert_eq!(
        contents.ruby,
        Some(Ruby {
            requirements: vec!["3.4.1".to_owned()],
            options: vec!["engine: 'jruby'".to_owned()],
            line: 2,
        })
    );
}

#[test]
fn logic_names_the_line_and_what_to_write() {
    refuses(
        &Gemfile,
        &[
            (
                "gem \"a\"\ngem \"b\" if x\n",
                Some(2),
                "can't use `if`. Write each gem",
            ),
            ("if x\n  gem \"a\"\nend\n", Some(1), "`if`"),
            ("v = \"1\"\ngem \"a\", v\n", Some(1), "`v`"),
            ("gem \"a\", V\n", Some(1), "`V`"),
            ("gem \"a\", \"#{v}\"\n", Some(1), "`\"#{v}\"`"),
            ("gem \"a\", ENV[\"V\"]\n", Some(1), "`ENV`"),
            (
                "gem \"a\", ENV.fetch(\"V\")\n",
                Some(1),
                "`ENV.fetch(\"V\")`",
            ),
            ("gem \"a\", *v\n", Some(1), "`*`"),
            ("%w[a b].each { |g| gem g }\n", Some(1), "`%w[a b]`"),
            ("gem name: \"a\"\n", Some(1), "no name"),
            (
                "\ngemspec\n",
                Some(2),
                "`gemspec` loads another file, and dx reads only the Gemfile. Write each gem",
            ),
            (
                "gem \"a\", path: \"../a\"\n",
                Some(1),
                "takes `path:`, and dx takes gems from rubygems.org only; depend on the Bazel target",
            ),
            (
                "gem \"a\", :git => \"https://example.com/a\"\n",
                Some(1),
                "takes `git:`",
            ),
            (
                "gem \"a\", install_if: true\n",
                Some(1),
                "takes `install_if:`, which dx does not read",
            ),
            (
                "path \"vendor\" do\n  gem \"a\"\nend\n",
                Some(1),
                "`path` takes gems from elsewhere",
            ),
            (
                "git \"https://example.com/a.git\" do\n  gem \"a\"\nend\n",
                Some(1),
                "`git` takes gems from elsewhere",
            ),
            (
                "source \"https://gems.example.com\" do\n  gem \"a\"\nend\n",
                Some(1),
                "a `source` block takes gems from elsewhere",
            ),
            (
                "eval_gemfile \"x\"\n",
                Some(1),
                "`eval_gemfile` loads another file",
            ),
            ("group :test do\n  gem \"a\"\n", Some(2), "ends too early"),
            ("gem \"a\nend\n", Some(1), "the text is not closed"),
            ("gem \"a\", [\"1\"\n", Some(1), "the `[` is not closed"),
            ("end\n", Some(1), "`end`"),
            ("<<<<<<< HEAD\n", None, "merge conflict marker on line 1"),
        ],
    );
}

#[test]
fn edits_keep_everything_else() {
    edits(
        &Gemfile,
        &[
            Edit {
                before: "source \"https://rubygems.org\"\n",
                change: Add("rack", "~> 3.1, >= 3.1.8", ""),
                after: Ok(
                    "source \"https://rubygems.org\"\ngem \"rack\", \"~> 3.1\", \">= 3.1.8\"\n",
                ),
            },
            Edit {
                before: "source \"s\"\n\ngem \"a\" # why\n# end\ngroup :test do\n  gem \"b\"\nend\n",
                change: Add("c", "", ""),
                after: Ok(
                    "source \"s\"\n\ngem \"a\" # why\ngem \"c\"\n# end\ngroup :test do\n  gem \"b\"\nend\n",
                ),
            },
            Edit {
                before: "group :test do\n  gem \"b\"\nend\n",
                change: Add("c", "", ""),
                after: Ok("gem \"c\"\n\ngroup :test do\n  gem \"b\"\nend\n"),
            },
            Edit {
                before: "gem \"a\"",
                change: Add("b", "1", "dev"),
                after: Ok("gem \"a\"\n\ngroup :development do\n  gem \"b\", \"1\"\nend\n"),
            },
            Edit {
                before: "group :development do\n    gem \"a\"\nend\n",
                change: Add("b", "1", "dev"),
                after: Ok("group :development do\n    gem \"a\"\n    gem \"b\", \"1\"\nend\n"),
            },
            Edit {
                before: "group :development do\nend\r\n",
                change: Add("b", "1", "dev"),
                after: Ok("group :development do\n  gem \"b\", \"1\"\r\nend\r\n"),
            },
            Edit {
                before: "gem 'a', '1', require: false\ngem 'a', '1', group: :test\n",
                change: Add("a", "2", "test"),
                after: Ok("gem 'a', '1', require: false\ngem 'a', '2', group: :test\n"),
            },
            Edit {
                before: "gem 'a', require: false\ngroup(:test) { }\n",
                change: Require("a", "2"),
                after: Err("`{`"),
            },
            Edit {
                before: "gem 'a', require: false\n",
                change: Require("a", ">= 2, < 3"),
                after: Ok("gem 'a', '>= 2', '< 3', require: false\n"),
            },
            Edit {
                before: "gem 'a',\n  '1', # one\n  '2', require: false\n",
                change: Require("a", ""),
                after: Ok("gem 'a', require: false\n"),
            },
            Edit {
                before: "gem 'a',\n  '1' # one\ngem 'b'; gem 'c'\ngroup :test do\n  gem 'a'\nend\n",
                change: Remove("a"),
                after: Ok("gem 'b'; gem 'c'\n"),
            },
            Edit {
                before: "gem 'a'\n\ngem 'b'\n\ngem 'c'\n",
                change: Remove("b"),
                after: Ok("gem 'a'\n\ngem 'c'\n"),
            },
            Edit {
                before: "source 's'\n\ngem 'a'\n\ngroup :test do\n  gem 'b'\nend\n",
                change: Remove("a"),
                after: Ok("source 's'\n\ngroup :test do\n  gem 'b'\nend\n"),
            },
            Edit {
                before: "gem 'a'\r\n\r\ngroup :test do\r\n  gem 'b'\r\nend\r\n",
                change: Remove("b"),
                after: Ok("gem 'a'\r\n"),
            },
            Edit {
                before: "platforms :mri do\n  group :test do\n    gem 'b'\n  end\nend\ngem 'a'\n",
                change: Remove("b"),
                after: Ok("gem 'a'\n"),
            },
            Edit {
                before: "group :test do\n  # why\n  gem 'b'\nend\n",
                change: Remove("b"),
                after: Ok("group :test do\n  # why\nend\n"),
            },
            Edit {
                before: "gem 'b'; gem 'c'\n",
                change: Remove("c"),
                after: Ok("gem 'b'; \n"),
            },
            Edit {
                before: "gem 'b'\n",
                change: Remove("c"),
                after: Err("\"c\" is not in the manifest"),
            },
            Edit {
                before: "",
                change: Add("a", "1\", path: \"x", ""),
                after: Err("dx can't write `a` to the Gemfile"),
            },
        ],
    );
}

#[test]
fn a_new_gemfile_takes_gems() {
    let text = Gemfile::TEMPLATE;
    reads(&Gemfile, text, &[]);
    assert_eq!(parse(text).unwrap().sources[0].url, "https://rubygems.org");
}

#[test]
fn broken_input_never_panics() {
    survives_broken_input(&Gemfile, RAILS, "new");
}
