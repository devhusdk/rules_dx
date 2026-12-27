use super::configured;
use crate::edit::request::ConfiguredKind;
use crate::edit::request::EditError;
use crate::edit::request::UpdateRequest;
use dx_ecosystems::UpdateSet;

const CPANFILE: &str =
    "requires 'Text::CSV', '== 2.00';\nrequires 'Moo', '>= 2.003';\nrequires 'Path::Tiny';\n";

const COMPOSER_JSON: &str = "{\n    \"require\": {\n        \"php\": \"^8.2\",\n        \"psr/log\": \"^1.1\"\n    },\n    \"require-dev\": {\n        \"phpunit/phpunit\": \"~10.0.1\"\n    }\n}\n";

fn ruby_request(package: &str, version: &str) -> UpdateRequest {
    configured(
        ConfiguredKind::Ruby,
        &["app/Gemfile"],
        None,
        &format!("bundle:{package}"),
        version,
    )
    .expect("ruby")
}

#[test]
fn ruby_edits_name_a_refresh_that_runs_under_any_repo_name() {
    let request = ruby_request("rake", "13.2.1");
    assert_eq!(
        request.target().refresh_command(),
        "dx update --apply set:rake"
    );
}

#[test]
fn ruby_widen_rewrites_only_the_gem_line_version() {
    let source = "source 'https://rubygems.org'\ngem 'rake', '1.0'\ngem \"rails\", \"~> 7.0\", require: false\ngem 'rake-extra', '1.0'\n";
    let edited = ruby_request("rake", "13.2.1")
        .plan_edit(source)
        .expect("rake");
    assert_eq!(
        edited,
        "source 'https://rubygems.org'\ngem 'rake', '13.2.1'\ngem \"rails\", \"~> 7.0\", require: false\ngem 'rake-extra', '1.0'\n"
    );
    let edited_2 = ruby_request("rails", "7.2.1.1")
        .plan_edit(source)
        .expect("rails");
    assert_eq!(edited_2, source.replace("\"~> 7.0\"", "\"~> 7.2.1.1\""));
    let call = "# gem \"rake\"\ngem(\"rake\",\n  \"~> 1.0\") # keep\n";
    assert_eq!(
        ruby_request("rake", "13.2.1")
            .plan_edit(call)
            .expect("call"),
        call.replace("~> 1.0", "~> 13.2.1")
    );
}

#[test]
fn ruby_widen_refuses_what_it_cannot_rewrite_literally() {
    for source in [
        "gem 'rake'\n",
        "gem 'rake', RAKE_VERSION\n",
        "gem 'rake', '>= 1.0', '< 3'\n",
        "gem 'rake', '!= 1.0'\n",
        "gem 'rake', '1.0'\ngem name\n",
    ] {
        assert!(
            matches!(
                ruby_request("rake", "2.0").plan_edit(source),
                Err(EditError::UnsupportedManifest { .. })
            ),
            "{source}"
        );
    }
    assert!(matches!(
        ruby_request("rake", "2.0").plan_edit("gem 'other', '1.0'\n"),
        Err(EditError::NotFound { .. })
    ));
    assert!(matches!(
        ruby_request("rake", "2.0").plan_edit("gem 'rake', '1.0'\ngem 'rake', '~> 1.1'\n"),
        Err(EditError::Ambiguous { count: 2, .. })
    ));
}

#[test]
fn ruby_versions_are_dotted_numbers() {
    drop(
        UpdateRequest::parse_configured_set(
            ConfiguredKind::Ruby,
            "bundle",
            &["Gemfile".to_owned()],
            None,
            "bundle:rake",
            "1.0.0.rc1",
        )
        .expect_err("expected an error"),
    );
}

fn cpan_request(module: &str, version: &str) -> Result<UpdateRequest, EditError> {
    configured(
        ConfiguredKind::Cpan,
        &["app/cpanfile"],
        None,
        &format!("set:{module}"),
        version,
    )
}

#[test]
fn cpan_edit_keeps_the_operator_and_quotes() {
    let request = cpan_request("Text::CSV", "2.06").expect("cpan");
    assert_eq!(request.package, "Text::CSV");
    assert_eq!(request.set, UpdateSet::Cpan);
    assert_eq!(
        request.plan_edit(CPANFILE).expect("eq"),
        CPANFILE.replace("== 2.00", "== 2.06")
    );
    let edited = cpan_request("Moo", "v2.5.1")
        .expect("cpan")
        .plan_edit(CPANFILE)
        .expect("ge");
    assert_eq!(edited, CPANFILE.replace(">= 2.003", ">= v2.5.1"));
}

#[test]
fn cpan_edit_finds_every_form_of_a_requires_statement() {
    for cpanfile in [
        "requires('Moo', '>= 2.003');\n",
        "requires 'Moo' => '>= 2.003';\n",
        "requires 'Moo',\n    '>= 2.003';\n",
        "on 'test' => sub { requires 'Moo', '2.003'; };\n",
        "\u{feff}# für 'Moo'\nrequires 'Moo', '2.003';\n",
    ] {
        let edited = cpan_request("Moo", "2.5")
            .expect("cpan")
            .plan_edit(cpanfile);
        assert_eq!(edited, Ok(cpanfile.replace("2.003", "2.5")), "{cpanfile}");
    }
}

#[test]
fn cpan_refuses_undeclared_and_unversioned_modules() {
    assert!(matches!(
        cpan_request("Other::Mod", "1.0")
            .expect("cpan")
            .plan_edit(CPANFILE),
        Err(EditError::NotFound { .. })
    ));
    let conflicting = "requires 'Moo', '1.0';\non 'test' => sub { requires 'Moo', '>= 2.0'; };\n";
    assert!(matches!(
        cpan_request("Moo", "3.0")
            .expect("cpan")
            .plan_edit(conflicting),
        Err(EditError::Ambiguous { count: 2, .. })
    ));
    assert!(matches!(
        cpan_request("Path::Tiny", "1.0")
            .expect("cpan")
            .plan_edit(CPANFILE),
        Err(EditError::UnsupportedManifest { .. })
    ));
}

fn composer_request(package: &str, version: &str) -> UpdateRequest {
    configured(
        ConfiguredKind::Composer,
        &["php/composer.json"],
        None,
        &format!("php:{package}"),
        version,
    )
    .expect("composer")
}

#[test]
fn composer_edit_keeps_the_operator() {
    let edited = composer_request("psr/log", "3.0.2")
        .plan_edit(COMPOSER_JSON)
        .expect("edit");
    assert_eq!(edited, COMPOSER_JSON.replace("^1.1", "^3.0.2"));
}

#[test]
fn composer_edit_reaches_require_dev() {
    let edited = composer_request("phpunit/phpunit", "11.0.0")
        .plan_edit(COMPOSER_JSON)
        .expect("edit");
    assert_eq!(edited, COMPOSER_JSON.replace("~10.0.1", "~11.0.0"));
}

#[test]
fn composer_edit_refuses_undeclared_and_complex_constraints() {
    assert!(matches!(
        composer_request("acme/other", "1.0.0").plan_edit(COMPOSER_JSON),
        Err(EditError::NotFound { .. })
    ));
    for constraint in ["^1.1 || ^2.0", "1.1.*", "dev-main", "^1.1@dev", "*"] {
        let complex = COMPOSER_JSON.replace("^1.1", constraint);
        assert!(
            matches!(
                composer_request("psr/log", "3.0.0").plan_edit(&complex),
                Err(EditError::UnsupportedManifest { .. })
            ),
            "{constraint}"
        );
    }
}

#[test]
fn cpan_versions_are_decimal_or_dotted() {
    for good in ["2.06", "1.002_003", "v1.0.35", "1.0.35", "3"] {
        assert!(cpan_request("Moo", good).is_ok(), "{good}");
    }
    for bad in [
        "1.0.", "1.0.3_5", "v1", "1.2_3_4", "2.0-rc1", "latest", "^2.0",
    ] {
        assert!(cpan_request("Moo", bad).is_err(), "{bad}");
    }
}

#[test]
fn cpan_selectors_split_at_the_first_colon_only() {
    let request = cpan_request("Text::CSV_XS", "1.0").expect("cpan");
    assert_eq!(request.package, "Text::CSV_XS");
    assert_eq!(request.target().refresh_selector(), "set:Text::CSV_XS");
    drop(cpan_request("Text::", "1.0").expect_err("expected an error"));
    drop(cpan_request("Text:CSV", "1.0").expect_err("expected an error"));
}
