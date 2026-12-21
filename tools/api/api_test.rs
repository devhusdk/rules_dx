#[cfg(test)]
mod tests {
    use dx_testing::RootPath;

    fn extraction_gaps(public: &[RootPath], extracted: &[&str]) -> Vec<String> {
        public
            .iter()
            .map(|path| match path.parent() {
                Some(package) => format!("//{package}:{}", path.file_name()),
                None => format!("//:{path}"),
            })
            .filter(|label| !extracted.contains(&label.as_str()))
            .map(|label| {
                format!(
                    "{label} is public but not extracted: add it to `_STARLARK_SRCS` in tools/api/BUILD.bazel"
                )
            })
            .collect()
    }

    #[test]
    fn every_public_bzl_file_is_extracted() {
        let extracted_text = dx_testing::env_text("DX_API_EXTRACTED");
        let public = dx_testing::env_rootpaths("DX_API_PUBLIC_BZL");
        assert!(!public.is_empty(), "DX_API_PUBLIC_BZL lists no files");
        let extracted: Vec<&str> = extracted_text.split_whitespace().collect();
        let gaps = extraction_gaps(&public, &extracted);
        assert!(gaps.is_empty(), "{}", gaps.join("\n"));
    }

    #[test]
    fn public_file_that_is_not_extracted_is_a_gap() {
        let gaps = extraction_gaps(
            &dx_testing::parse_rootpaths("go/defs.bzl rust/defs.bzl"),
            &["//rust:defs.bzl"],
        );
        assert_eq!(gaps.len(), 1, "{gaps:?}");
        assert!(
            gaps.first()
                .is_some_and(|gap| gap.starts_with("//go:defs.bzl ")),
            "{gaps:?}"
        );
    }
}
