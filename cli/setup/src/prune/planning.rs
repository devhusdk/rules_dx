use crate::prune::records::SetupRecordView;
use core::mem;
use dx_atomic_fs::lease::GenerationUse;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GenerationView {
    pub hex: String,
    pub kind: GenerationUse,
}

#[derive(Clone, Copy, Debug)]
pub struct PruneInputs<'a> {
    pub active_generation_hexes: &'a [String],
    pub active_setup_hexes: &'a [String],
    pub current_hex: Option<&'a str>,
    pub generations: &'a [GenerationView],
    pub observation_unknown: bool,
    pub previous_hex: Option<&'a str>,
    pub records: &'a [SetupRecordView],
    pub unmanaged_names: &'a [String],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrunePlan {
    pub observation_unknown: bool,
    pub preserved_current: Option<String>,
    pub preserved_unobserved_generations: Vec<GenerationView>,
    pub preserved_unobserved_setup_records: Vec<String>,
    pub prune_generations: Vec<GenerationView>,
    pub prune_setup_records: Vec<String>,
    pub refused_unmanaged: Vec<String>,
}

#[must_use]
#[inline]
pub fn plan_prune(inputs: PruneInputs<'_>) -> PrunePlan {
    let mut retained: Vec<&str> = Vec::new();
    if let Some(current) = inputs.current_hex {
        retained.push(current);
    }
    retained.extend(inputs.active_setup_hexes.iter().map(String::as_str));
    retained.sort_unstable();
    retained.dedup();

    let mut prune_setup_records: Vec<String> = inputs
        .records
        .iter()
        .filter(|record| !retained.contains(&record.hex.as_str()))
        .map(|record| record.hex.clone())
        .collect();
    prune_setup_records.sort();
    prune_setup_records.dedup();

    let mut referenced: Vec<(GenerationUse, &str)> = Vec::new();
    for record in inputs.records {
        if retained.contains(&record.hex.as_str()) {
            referenced.push((GenerationUse::Environment, record.environment_hex.as_str()));
            referenced.push((GenerationUse::Generated, record.generated_hex.as_str()));
        }
    }
    let mut prune_generations: Vec<GenerationView> = inputs
        .generations
        .iter()
        .filter(|generation| {
            !inputs
                .active_generation_hexes
                .iter()
                .any(|active| active == &generation.hex)
                && !referenced
                    .iter()
                    .any(|entry| entry.0 == generation.kind && entry.1 == generation.hex.as_str())
        })
        .cloned()
        .collect();
    prune_generations.sort_by(|left, right| {
        left.kind
            .dir_name()
            .cmp(right.kind.dir_name())
            .then_with(|| left.hex.cmp(&right.hex))
    });

    let mut refused_unmanaged: Vec<String> = inputs.unmanaged_names.to_vec();
    refused_unmanaged.sort();
    refused_unmanaged.dedup();

    let mut preserved_unobserved_setup_records = Vec::new();
    let mut preserved_unobserved_generations = Vec::new();
    if inputs.observation_unknown {
        match inputs.previous_hex {
            None => {
                preserved_unobserved_setup_records = mem::take(&mut prune_setup_records);
                preserved_unobserved_generations = mem::take(&mut prune_generations);
            }
            Some(previous) => {
                let sides = inputs
                    .records
                    .iter()
                    .find(|record| record.hex == previous)
                    .map(|record| {
                        (
                            record.environment_hex.as_str(),
                            record.generated_hex.as_str(),
                        )
                    });
                let of_previous = |generation: &GenerationView| {
                    sides.is_some_and(|(environment, generated)| match generation.kind {
                        GenerationUse::Environment => generation.hex == environment,
                        GenerationUse::Generated => generation.hex == generated,
                        _ => false,
                    })
                };
                (preserved_unobserved_setup_records, prune_setup_records) = prune_setup_records
                    .into_iter()
                    .partition(|hex| hex == previous);
                (preserved_unobserved_generations, prune_generations) =
                    prune_generations.into_iter().partition(of_previous);
            }
        }
    }

    PrunePlan {
        observation_unknown: inputs.observation_unknown,
        preserved_current: inputs.current_hex.map(str::to_owned),
        preserved_unobserved_generations,
        preserved_unobserved_setup_records,
        prune_generations,
        prune_setup_records,
        refused_unmanaged,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prune::records::validate_record;

    fn digest(tag: char) -> String {
        tag.to_string().repeat(64)
    }

    fn record(env: char, gen_id: char) -> SetupRecordView {
        let environment_hex = digest(env);
        let generated_hex = digest(gen_id);
        let pair = crate::SetupPair {
            environment: crate::GenerationId::new(&environment_hex).expect("env digest"),
            generated: crate::GenerationId::new(&generated_hex).expect("gen digest"),
        };
        let hex = crate::setup_hex(&pair);
        validate_record(&hex, &environment_hex, &generated_hex).expect("valid record")
    }

    fn generation(kind: GenerationUse, tag: char) -> GenerationView {
        GenerationView {
            hex: digest(tag),
            kind,
        }
    }

    fn inputs<'a>(
        records: &'a [SetupRecordView],
        generations: &'a [GenerationView],
        current_hex: Option<&'a str>,
    ) -> PruneInputs<'a> {
        PruneInputs {
            active_generation_hexes: &[],
            active_setup_hexes: &[],
            current_hex,
            generations,
            observation_unknown: false,
            previous_hex: None,
            records,
            unmanaged_names: &[],
        }
    }

    #[test]
    fn current_record_and_its_generations_are_preserved() {
        let current = record('1', '2');
        let stale = record('3', '4');
        let records = vec![current.clone(), stale.clone()];
        let generations = vec![
            generation(GenerationUse::Environment, '1'),
            generation(GenerationUse::Generated, '2'),
            generation(GenerationUse::Environment, '3'),
            generation(GenerationUse::Generated, '4'),
        ];
        let plan = plan_prune(inputs(&records, &generations, Some(&current.hex)));
        assert_eq!(plan.prune_setup_records, vec![stale.hex]);
        assert_eq!(
            plan.prune_generations,
            vec![
                generation(GenerationUse::Environment, '3'),
                generation(GenerationUse::Generated, '4'),
            ]
        );
        assert_eq!(plan.preserved_current, Some(current.hex));
        assert_eq!(plan.refused_unmanaged, Vec::<String>::new());
    }

    #[test]
    fn generations_shared_with_retained_records_are_preserved() {
        let current = record('1', '2');
        let records = vec![current.clone()];
        let generations = vec![
            generation(GenerationUse::Environment, '1'),
            generation(GenerationUse::Generated, '2'),
        ];
        let plan = plan_prune(inputs(&records, &generations, Some(&current.hex)));
        assert_eq!(plan.prune_setup_records, Vec::<String>::new());
        assert_eq!(plan.prune_generations, Vec::<GenerationView>::new());
    }

    #[test]
    fn only_active_records_and_generations_are_preserved() {
        let current = record('1', '2');
        let active_record = record('3', '4');
        let idle = record('7', '8');
        let records = vec![current.clone(), active_record.clone(), idle.clone()];
        let generations = vec![
            generation(GenerationUse::Environment, '3'),
            generation(GenerationUse::Generated, '4'),
            generation(GenerationUse::Environment, '5'),
            generation(GenerationUse::Environment, '7'),
            generation(GenerationUse::Generated, '8'),
        ];
        let active_setup = vec![active_record.hex];
        let active_generations = vec![digest('5')];
        let plan = plan_prune(PruneInputs {
            active_generation_hexes: &active_generations,
            active_setup_hexes: &active_setup,
            current_hex: Some(&current.hex),
            generations: &generations,
            observation_unknown: false,
            previous_hex: None,
            records: &records,
            unmanaged_names: &[],
        });
        assert_eq!(plan.prune_setup_records, vec![idle.hex]);
        assert_eq!(
            plan.prune_generations,
            vec![
                generation(GenerationUse::Environment, '7'),
                generation(GenerationUse::Generated, '8'),
            ]
        );
    }

    #[test]
    fn unmanaged_names_are_refused_never_pruned() {
        let records = vec![record('1', '2')];
        let unmanaged = vec!["latest".to_owned(), "not-hex".to_owned()];
        let plan = plan_prune(PruneInputs {
            active_generation_hexes: &[],
            active_setup_hexes: &[],
            current_hex: None,
            generations: &[],
            observation_unknown: false,
            previous_hex: None,
            records: &records,
            unmanaged_names: &unmanaged,
        });
        assert_eq!(plan.refused_unmanaged, unmanaged);
        assert!(
            !plan
                .prune_setup_records
                .iter()
                .any(|hex| unmanaged.contains(hex))
        );
    }

    #[test]
    fn unknown_observation_preserves_instead_of_pruning_by_default() {
        let current = record('1', '2');
        let stale = record('3', '4');
        let records = vec![current.clone(), stale.clone()];
        let generations = vec![
            generation(GenerationUse::Environment, '3'),
            generation(GenerationUse::Generated, '4'),
        ];
        let plan = plan_prune(PruneInputs {
            active_generation_hexes: &[],
            active_setup_hexes: &[],
            current_hex: Some(&current.hex),
            generations: &generations,
            observation_unknown: true,
            previous_hex: None,
            records: &records,
            unmanaged_names: &[],
        });
        assert!(plan.observation_unknown);
        assert_eq!(plan.prune_setup_records, Vec::<String>::new());
        assert_eq!(plan.prune_generations, Vec::<GenerationView>::new());
        assert_eq!(plan.preserved_unobserved_setup_records, vec![stale.hex]);
        assert_eq!(plan.preserved_unobserved_generations, generations);
        assert_eq!(plan.preserved_current, Some(current.hex));
    }

    #[test]
    fn unknown_observation_keeps_current_and_previous_only() {
        let current = record('1', '2');
        let previous = record('3', '4');
        let older = record('5', '6');
        let records = vec![current.clone(), previous.clone(), older.clone()];
        let generations = vec![
            generation(GenerationUse::Environment, '1'),
            generation(GenerationUse::Generated, '2'),
            generation(GenerationUse::Environment, '3'),
            generation(GenerationUse::Generated, '4'),
            generation(GenerationUse::Environment, '5'),
            generation(GenerationUse::Generated, '6'),
        ];
        let plan = plan_prune(PruneInputs {
            observation_unknown: true,
            previous_hex: Some(&previous.hex),
            ..inputs(&records, &generations, Some(&current.hex))
        });
        assert_eq!(plan.prune_setup_records, vec![older.hex]);
        assert_eq!(
            plan.prune_generations,
            vec![
                generation(GenerationUse::Environment, '5'),
                generation(GenerationUse::Generated, '6'),
            ]
        );
        assert_eq!(plan.preserved_unobserved_setup_records, vec![previous.hex]);
        assert_eq!(
            plan.preserved_unobserved_generations,
            vec![
                generation(GenerationUse::Environment, '3'),
                generation(GenerationUse::Generated, '4'),
            ]
        );
    }

    #[test]
    fn known_observation_ignores_previous() {
        let current = record('1', '2');
        let previous = record('3', '4');
        let records = vec![current.clone(), previous.clone()];
        let plan = plan_prune(PruneInputs {
            previous_hex: Some(&previous.hex),
            ..inputs(&records, &[], Some(&current.hex))
        });
        assert_eq!(plan.prune_setup_records, vec![previous.hex]);
        assert_eq!(
            plan.preserved_unobserved_setup_records,
            Vec::<String>::new()
        );
        assert_eq!(
            plan.preserved_unobserved_generations,
            Vec::<GenerationView>::new()
        );
    }
}
