#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use std::fs;
    use std::process::Command;

    use documentation_ir::proto::{DocIr, SymbolKind};
    use documentation_ir::validate_shard;
    use shard_test_support::{line_of, shard, symbol};

    #[test]
    fn the_fixture_shard_has_the_exact_symbols() {
        let shard = shard("DX_FIXTURE_SHARD").unwrap();
        validate_shard(&shard).expect("validate_shard passes");
        assert_eq!(
            (shard.language.as_str(), shard.package.as_str()),
            ("vue", "ui")
        );
        let ids: Vec<&str> = shard.symbols.iter().map(|sym| sym.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "vue:ui:ActionButton",
                "vue:ui:ActionButton.event_press",
                "vue:ui:ActionButton.event_update~3AmodelValue",
                "vue:ui:ActionButton.exposed_clicks",
                "vue:ui:ActionButton.exposed_focus",
                "vue:ui:ActionButton.prop_disabled",
                "vue:ui:ActionButton.prop_label",
                "vue:ui:ActionButton.prop_modelValue",
                "vue:ui:ActionButton.prop_size",
                "vue:ui:ActionButton.slot_default",
                "vue:ui:StatusBadge",
                "vue:ui:StatusBadge.prop_text",
            ]
        );
    }

    #[test]
    fn kinds_signatures_and_docs_match_the_sources() {
        let shard = shard("DX_FIXTURE_SHARD").unwrap();
        let sig = |id: &str| symbol(&shard, id).unwrap().signature_text.clone();
        assert_eq!(sig("vue:ui:ActionButton"), "component ActionButton");
        assert_eq!(sig("vue:ui:ActionButton.prop_label"), "label: string");
        assert_eq!(
            sig("vue:ui:ActionButton.prop_size"),
            "size?: number | undefined = 12"
        );
        assert_eq!(
            sig("vue:ui:ActionButton.prop_disabled"),
            "disabled?: boolean | undefined = false"
        );
        assert_eq!(
            sig("vue:ui:ActionButton.event_press"),
            "(event: \"press\", id: number): void"
        );
        assert_eq!(
            sig("vue:ui:ActionButton.exposed_focus"),
            "focus: () => void"
        );
        assert_eq!(sig("vue:ui:ActionButton.exposed_clicks"), "clicks: number");
        assert_eq!(
            symbol(&shard, "vue:ui:ActionButton.exposed_focus")
                .unwrap()
                .kind,
            i32::from(SymbolKind::Method)
        );
        assert_eq!(
            symbol(&shard, "vue:ui:ActionButton.exposed_clicks")
                .unwrap()
                .kind,
            i32::from(SymbolKind::Field)
        );
        assert_eq!(
            symbol(&shard, "vue:ui:ActionButton.slot_default")
                .unwrap()
                .kind,
            i32::from(SymbolKind::Slot)
        );
        assert_eq!(
            symbol(&shard, "vue:ui:StatusBadge").unwrap().doc_markdown,
            "A small status badge."
        );
        assert_eq!(
            symbol(&shard, "vue:ui:ActionButton.prop_label")
                .unwrap()
                .doc_markdown,
            "Text shown inside the button."
        );
    }

    #[test]
    fn source_lines_follow_the_file_bytes_including_non_ascii_comments() {
        let shard = shard("DX_FIXTURE_SHARD").unwrap();
        let source = fs::read_to_string(dx_testing::env_file("DX_FIXTURE_BUTTON_SOURCE"))
            .expect("read ActionButton.vue");
        assert!(
            source.contains("Gr\u{f6}\u{df}e"),
            "the fixture keeps its non-ASCII comment"
        );
        for (id, needle) in [
            ("vue:ui:ActionButton.prop_label", "  label: string;"),
            ("vue:ui:ActionButton.prop_size", "  size?: number;"),
            ("vue:ui:ActionButton.prop_disabled", "  disabled?: boolean;"),
        ] {
            let reference = symbol(&shard, id).unwrap().source.clone().expect("source");
            assert_eq!(
                reference.file, "tools/docs/components/fixture/vue/src/ActionButton.vue",
                "{id}"
            );
            assert_eq!(
                reference.line,
                line_of("DX_FIXTURE_BUTTON_SOURCE", needle).unwrap(),
                "{id}"
            );
        }
    }

    #[test]
    fn the_configuration_variation_is_observable() {
        let strict = shard("DX_FIXTURE_SHARD").unwrap();
        let loose = shard("DX_FIXTURE_LOOSE_SHARD").unwrap();
        let ids = |doc: &DocIr| {
            doc.symbols
                .iter()
                .map(|sym| sym.id.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(&strict), ids(&loose));
        assert_eq!(
            symbol(&loose, "vue:ui:ActionButton.prop_size")
                .unwrap()
                .signature_text,
            "size?: number = 12"
        );
        let config = |doc: &DocIr| {
            String::from_utf8(
                symbol(doc, "vue:ui:ActionButton").unwrap().extensions[0]
                    .value
                    .clone(),
            )
            .expect("utf8")
        };
        assert!(
            config(&strict).starts_with("tsconfig=tsconfig.json;"),
            "{}",
            config(&strict)
        );
        assert!(
            config(&loose).starts_with("tsconfig=tsconfig.loose.json;"),
            "{}",
            config(&loose)
        );
        assert!(
            config(&strict).contains(
                ";meta-json=dx-component-meta/1;vue-component-meta=3.4.1;typescript=6.0.3"
            )
        );
    }

    #[test]
    fn the_converter_fails_without_writing_on_bad_metadata() {
        let scratch = dx_test_scratch::tempdir("component_extract");
        let dir = scratch.path();
        let meta = fs::read_to_string(dx_testing::env_file("DX_FIXTURE_META")).expect("meta");
        let cases = [
            ("corrupt", "{ not json".to_owned()),
            (
                "schema",
                meta.replace("dx-component-meta/1", "dx-component-meta/9"),
            ),
            (
                "framework",
                meta.replace("\"framework\": \"vue\"", "\"framework\": \"svelte\""),
            ),
            (
                "empty",
                "{\"schema\":\"dx-component-meta/1\",\"framework\":\"vue\",\"components\":[]}"
                    .to_owned(),
            ),
        ];
        for (name, body) in cases {
            let input = dir.join(format!("{name}.json"));
            let out = dir.join(format!("{name}.pb"));
            fs::write(&input, body).expect("write");
            let status = Command::new(dx_testing::env_file("DX_COMPONENT_EXTRACT"))
                .arg("component_extract")
                .args(["--meta"])
                .arg(&input)
                .arg("--out")
                .arg(&out)
                .args(["--language", "vue", "--package", "ui"])
                .run_output()
                .expect("run");
            assert_eq!(
                status.status.code(),
                Some(1i32),
                "{name}: {}",
                String::from_utf8_lossy(&status.stderr)
            );
            assert!(!out.exists(), "{name} must not write a stub");
        }
    }

    #[test]
    fn the_svelte_shard_has_exact_symbols_signatures_docs_and_lines() {
        let shard = shard("DX_SVELTE_SHARD").unwrap();
        validate_shard(&shard).expect("validate_shard passes");
        assert_eq!(
            (shard.language.as_str(), shard.package.as_str()),
            ("svelte", "ui")
        );
        let ids: Vec<&str> = shard.symbols.iter().map(|sym| sym.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "svelte:ui:Card",
                "svelte:ui:Card.prop_onselect",
                "svelte:ui:Card.prop_rows",
                "svelte:ui:Card.prop_title",
                "svelte:ui:Card.slot_children",
                "svelte:ui:Card.slot_footer",
                "svelte:ui:Tag",
                "svelte:ui:Tag.prop_label",
            ]
        );
        let sig = |id: &str| symbol(&shard, id).unwrap().signature_text.clone();
        assert_eq!(sig("svelte:ui:Card.prop_title"), "title: string");
        assert_eq!(sig("svelte:ui:Card.prop_rows"), "rows?: number = 3");
        assert_eq!(
            symbol(&shard, "svelte:ui:Card.prop_title")
                .unwrap()
                .doc_markdown,
            "Heading of the card."
        );
        assert_eq!(
            symbol(&shard, "svelte:ui:Card.slot_footer").unwrap().kind,
            i32::from(SymbolKind::Slot)
        );
        for (id, needle) in [
            ("svelte:ui:Card.prop_title", "    title: string;"),
            ("svelte:ui:Card.prop_rows", "    rows?: number;"),
            ("svelte:ui:Card.prop_onselect", "    onselect?:"),
            ("svelte:ui:Card.slot_children", "    children: Snippet;"),
            ("svelte:ui:Card.slot_footer", "    footer?: Snippet"),
        ] {
            let reference = symbol(&shard, id).unwrap().source.clone().expect("source");
            assert_eq!(
                reference.file, "tools/docs/components/fixture/svelte/src/Card.svelte",
                "{id}"
            );
            assert_eq!(
                reference.line,
                line_of("DX_SVELTE_CARD_SOURCE", needle).unwrap(),
                "{id}"
            );
        }
    }

    #[test]
    fn the_astro_shard_has_exact_symbols_signatures_docs_and_lines() {
        let shard = shard("DX_ASTRO_SHARD").unwrap();
        validate_shard(&shard).expect("validate_shard passes");
        assert_eq!(
            (shard.language.as_str(), shard.package.as_str()),
            ("astro", "ui")
        );
        let ids: Vec<&str> = shard.symbols.iter().map(|sym| sym.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "astro:ui:Hero",
                "astro:ui:Hero.prop_links",
                "astro:ui:Hero.prop_title",
                "astro:ui:Hero.slot_default",
                "astro:ui:Hero.slot_footer",
                "astro:ui:Note",
                "astro:ui:Note.prop_text",
            ]
        );
        let sig = |id: &str| symbol(&shard, id).unwrap().signature_text.clone();
        assert_eq!(sig("astro:ui:Hero.prop_title"), "title: string");
        assert_eq!(sig("astro:ui:Hero.prop_links"), "links?: number = 3");
        assert_eq!(
            symbol(&shard, "astro:ui:Hero.prop_title")
                .unwrap()
                .doc_markdown,
            "Heading of the hero."
        );
        assert_eq!(
            symbol(&shard, "astro:ui:Hero.slot_footer").unwrap().kind,
            i32::from(SymbolKind::Slot)
        );
        for (id, needle) in [
            ("astro:ui:Hero.prop_title", "  title: string;"),
            ("astro:ui:Hero.prop_links", "  links?: number;"),
            ("astro:ui:Hero.slot_default", "<slot />"),
            ("astro:ui:Hero.slot_footer", "<slot name=\"footer\" />"),
        ] {
            let reference = symbol(&shard, id).unwrap().source.clone().expect("source");
            assert_eq!(
                reference.file, "tools/docs/components/fixture/astro/src/Hero.astro",
                "{id}"
            );
            assert_eq!(
                reference.line,
                line_of("DX_ASTRO_HERO_SOURCE", needle).unwrap(),
                "{id}"
            );
        }
    }

    #[test]
    fn the_mdx_shard_has_exact_symbols_signatures_docs_and_lines() {
        let shard = shard("DX_MDX_SHARD").unwrap();
        validate_shard(&shard).expect("validate_shard passes");
        assert_eq!(
            (shard.language.as_str(), shard.package.as_str()),
            ("mdx", "ui")
        );
        let ids: Vec<&str> = shard.symbols.iter().map(|sym| sym.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "mdx:ui:Intro",
                "mdx:ui:Intro.exposed_greet",
                "mdx:ui:Intro.exposed_limit",
                "mdx:ui:Intro.prop_size",
                "mdx:ui:Intro.prop_title",
                "mdx:ui:Outro",
                "mdx:ui:Outro.exposed_farewell",
            ]
        );
        let sig = |id: &str| symbol(&shard, id).unwrap().signature_text.clone();
        assert_eq!(sig("mdx:ui:Intro.exposed_limit"), "limit: number");
        assert_eq!(
            sig("mdx:ui:Intro.exposed_greet"),
            "greet: (name: string) => string"
        );
        assert_eq!(
            symbol(&shard, "mdx:ui:Intro.exposed_greet")
                .unwrap()
                .doc_markdown,
            "Greets someone.\n\n**@param** name Who to greet.\n\n**@returns**"
        );
        for (id, needle) in [
            ("mdx:ui:Intro.exposed_limit", "export const limit"),
            ("mdx:ui:Intro.exposed_greet", "export function greet"),
            ("mdx:ui:Intro.prop_title", "props.title"),
            ("mdx:ui:Intro.prop_size", "props.size"),
        ] {
            let reference = symbol(&shard, id).unwrap().source.clone().expect("source");
            assert_eq!(
                reference.file, "tools/docs/components/fixture/mdx/src/Intro.mdx",
                "{id}"
            );
            assert_eq!(
                reference.line,
                line_of("DX_MDX_INTRO_SOURCE", needle).unwrap(),
                "{id}"
            );
        }
        for key in ["author", "Welcome", "prose"] {
            assert!(
                shard.symbols.iter().all(|sym| !sym.id.contains(key)),
                "{key} became a symbol"
            );
        }
    }

    #[test]
    fn another_subcommand_is_a_usage_error() {
        let output = Command::new(dx_testing::env_file("DX_COMPONENT_EXTRACT"))
            .arg("other")
            .run_output()
            .expect("run component_extract");
        dx_testing::assert_exit_code(&output, 2);
        assert_eq!(
            String::from_utf8_lossy(&output.stderr),
            "component_extract: the first argument must be component_extract\n"
        );
    }
}
