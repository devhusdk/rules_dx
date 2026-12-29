#[cfg(test)]
mod tests {
    use std::env;

    use dx_import::{Imported, Request};
    use dx_test_scratch::{tempdir, write_file};
    use dx_testing::resolve_runfiles;

    const VARIABLES: &str = "source \"https://rubygems.org\"
ruby \"3.3.1\"
rack = \"~> 3.1\"
gem \"rack\", rack
%w[rspec simplecov].each { |name| gem name, group: %i[test development] }
gem \"pg\", \">= 1.0\", \"< 2\", platforms: :mri, require: false if RUBY_VERSION > \"3\"
gem \"never\" if RUBY_VERSION < \"3\"
eval_gemfile \"more.rb\"
plugin \"tidy\"
";

    const VARIABLES_OUT: &str = "source \"https://rubygems.org\"

gem \"json\", require: \"json/ext\"
gem \"pg\", \"< 2\", \">= 1.0\", require: false, platforms: [:mri]
gem \"rack\", \"~> 3.1\"

group :development, :test do
  gem \"rspec\"
  gem \"simplecov\"
end
";

    const SOURCES: &str = "source \"https://rubygems.org\"
source \"https://user:secret@gems.example.com\" do
  gem \"private\"
end
gem \"forked\", git: \"https://github.com/example/forked\", branch: \"main\"
gemspec
";

    const OWN: &str = "source \"https://rubygems.org\"
gemspec
gem \"helper\", path: \"gems/helper\"
gem \"elsewhere\", path: \"gems/elsewhere\"
gem \"rack\" if RUBY_VERSION >= \"3\"
";

    const HELPER_SPEC: &str = "Gem::Specification.new do |spec|
  spec.name = \"helper\"
  spec.version = \"1.0\"
  spec.summary = \"helper\"
  spec.authors = [\"a\"]
  spec.add_dependency \"json\", \"~> 2.9\"
end
";

    const ELSEWHERE_SPEC: &str = "Gem::Specification.new do |spec|
  spec.name = \"elsewhere\"
  spec.version = \"1.0\"
  spec.summary = \"elsewhere\"
  spec.authors = [\"a\"]
  spec.require_paths = [\"src\"]
end
";

    const OWN_OUT: &str = "source \"https://rubygems.org\"

gem \"json\", \"~> 2.9\"
gem \"rack\"
gem \"rake\", \"~> 13.0\"

group :development do
  gem \"minitest\"
end
";

    const SPEC: &str = "Gem::Specification.new do |spec|
  spec.name = \"own\"
  spec.version = \"1.0\"
  spec.summary = \"own\"
  spec.authors = [\"a\"]
  spec.add_dependency \"rake\", \"~> 13.0\"
  spec.add_development_dependency \"minitest\"
end
";

    const SOURCES_OUT: &str = "source \"https://rubygems.org\"

gem \"rake\", \"~> 13.0\"

group :development do
  gem \"minitest\"
end
";

    fn import(files: &[(&str, &str)], asked: &[&str]) -> Result<Imported, String> {
        let dir = tempdir("ruby-import-");
        for (rel, text) in files {
            write_file(dir.path(), rel, text);
        }
        let driver = resolve_runfiles(&env::var("DRIVER").unwrap());
        let request = Request {
            files: asked.iter().map(|&file| file.to_owned()).collect(),
            root: dir.path().to_path_buf(),
        };
        ruby_import::import(&driver, &request).map_err(|error| error.to_string())
    }

    #[test]
    fn bundler_reads_the_gems_and_dx_writes_them_plain() {
        for (files, asked, manifest, left) in [
            (
                &[
                    ("Gemfile", VARIABLES),
                    ("more.rb", "gem \"json\", require: \"json/ext\"\n"),
                ][..],
                &["Gemfile"][..],
                VARIABLES_OUT,
                &["Gemfile:2 ruby 3.3.1", "Gemfile:9 plugin tidy"][..],
            ),
            (
                &[("app/Gemfile", SOURCES), ("app/own.gemspec", SPEC)],
                &["app/Gemfile"],
                SOURCES_OUT,
                &[
                    "app/Gemfile:3 gem private from https://gems.example.com/",
                    "app/Gemfile:5 gem forked from git https://github.com/example/forked",
                    "app/Gemfile:6 gem own from .",
                ],
            ),
            (
                &[
                    ("Gemfile", OWN),
                    ("own.gemspec", SPEC),
                    ("lib/own.rb", ""),
                    ("gems/helper/helper.gemspec", HELPER_SPEC),
                    ("gems/helper/lib/helper.rb", ""),
                    ("gems/elsewhere/elsewhere.gemspec", ELSEWHERE_SPEC),
                    ("gems/elsewhere/src/elsewhere.rb", ""),
                ],
                &["Gemfile"],
                OWN_OUT,
                &["Gemfile:4 gem elsewhere from gems/elsewhere"],
            ),
        ] {
            let imported = import(files, asked).unwrap();
            assert_eq!(imported.manifest, manifest);
            let unmoved: Vec<String> = imported
                .unmoved
                .iter()
                .map(|entry| {
                    let line = entry.line.map_or_else(String::new, |line| line.to_string());
                    format!("{}:{line} {}", entry.file, entry.what)
                })
                .collect();
            assert_eq!(unmoved, left);
        }
    }

    #[test]
    fn a_gemfile_that_bundler_refuses_is_an_error_that_names_it() {
        for (text, reason) in [
            ("gem \"rack\"\ngem missing\n", "missing"),
            ("gem \"rack\n", "Gemfile"),
            (
                "gem \"rack\"\ngem \"own\", path: \"gone\"\n",
                "does not exist",
            ),
        ] {
            let error = import(&[("app/Gemfile", text)], &["app/Gemfile"]).unwrap_err();
            assert!(error.starts_with("app/Gemfile: "), "{error}");
            assert!(error.contains(reason), "{error}");
            assert!(!error.contains("import.rb"), "{error}");
        }
    }
}
