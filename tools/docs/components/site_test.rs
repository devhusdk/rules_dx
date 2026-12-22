#[cfg(test)]
mod tests {
    use documentation_ir::proto::DocIr;
    use shard_test_support::shard;

    fn fixture() -> DocIr {
        shard("DX_FIXTURE_SHARD").unwrap()
    }

    #[test]
    fn components_render_with_member_groups_and_search_records() {
        let rendered = dx_site_aggregate::render(&[fixture()], "").expect("render");
        assert!(
            rendered.api.contains("## Vue components `ui`"),
            "{}",
            rendered.api
        );
        let page = &rendered.pages["vue/ui/ActionButton.md"];
        assert!(
            page.starts_with("# `ActionButton.vue`\n\n```ts\ncomponent ActionButton\n```\n"),
            "{page}"
        );
        for group in ["Props: ", "Events: ", "Slots: ", "Exposed: "] {
            assert!(
                page.contains(&format!("\n{group}")),
                "{group} missing in {page}"
            );
        }
        let prop = &rendered.pages["vue/ui/ActionButton.prop_label.md"];
        assert!(prop.contains("```ts\nlabel: string\n```"), "{prop}");
        assert!(
            prop.contains("Member of: [`ActionButton.vue`](ActionButton.md)"),
            "{prop}"
        );
        assert!(
            rendered.summary.contains("ActionButton.vue"),
            "{}",
            rendered.summary
        );
        assert!(
            rendered
                .pages
                .contains_key("vue/ui/ActionButton.event_update~3AmodelValue.md"),
            "{}",
            rendered.summary
        );
        assert!(
            rendered.records.contains("ActionButton.vue prop_label"),
            "{}",
            rendered.records
        );
    }

    #[test]
    fn svelte_and_astro_components_render_with_member_groups_and_search_records() {
        for (env, stem, title) in [
            ("DX_SVELTE_SHARD", "svelte/ui/Card", "Card.svelte"),
            ("DX_ASTRO_SHARD", "astro/ui/Hero", "Hero.astro"),
        ] {
            let rendered = dx_site_aggregate::render(&[shard(env).unwrap()], "").expect("render");
            let page = &rendered.pages[&format!("{stem}.md")];
            assert!(page.starts_with(&format!("# `{title}`")), "{page}");
            for group in ["Props: ", "Slots: "] {
                assert!(
                    page.contains(&format!("\n{group}")),
                    "{group} missing in {page}"
                );
            }
            let prop = &rendered.pages[&format!("{stem}.prop_title.md")];
            assert!(prop.contains("```text\ntitle: string\n```"), "{prop}");
            assert!(
                rendered.records.contains(&format!("{title} prop_title")),
                "{}",
                rendered.records
            );
        }
    }

    #[test]
    fn mdx_components_render() {
        let rendered =
            dx_site_aggregate::render(&[shard("DX_MDX_SHARD").unwrap()], "").expect("render");
        let page = &rendered.pages["mdx/ui/Intro.md"];
        assert!(page.starts_with("# `Intro.mdx`"), "{page}");
        assert!(
            rendered.pages.contains_key("mdx/ui/Intro.prop_title.md"),
            "{}",
            rendered.summary
        );
    }
}
