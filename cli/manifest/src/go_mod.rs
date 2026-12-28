use crate::{Dependency, Error, Format, Manifest, NORMAL, New};
use dx_gomod::GoEditError;

#[derive(Clone, Copy, Debug)]
pub struct GoMod;

fn reworded(name: &str, error: GoEditError) -> Error {
    match error {
        GoEditError::Ambiguous(count) => Error::new(format!("{name:?} is required {count} times")),
        GoEditError::Invalid(message) => Error::new(message),
        GoEditError::NotFound => Error::absent(name),
    }
}

impl Format for GoMod {
    #[inline]
    fn add(&self, text: &str, new: &New<'_>) -> Result<String, Error> {
        if new.group != NORMAL {
            return Err(Error::new(
                "Go has no dependency groups; add the module without one",
            ));
        }
        if self.declares(text, new.name)? {
            return self.set_requirement(text, new.name, new.requirement);
        }
        dx_gomod::insert_require(text, new.name, new.requirement)
            .map_err(|error| reworded(new.name, error))
    }

    #[inline]
    fn moved(&self, _requirement: &str, version: &str) -> Option<String> {
        Some(self.requirement(version))
    }

    #[inline]
    fn read(&self, text: &str) -> Result<Manifest, Error> {
        let file = dx_gomod::parse_mod(text).map_err(Error::new)?;
        let lines = dx_gomod::require_lines(text).map_err(Error::new)?;
        Ok(Manifest {
            dependencies: file
                .require
                .into_iter()
                .zip(lines)
                .map(|(requirement, line)| Dependency {
                    group: NORMAL.to_owned(),
                    line,
                    name: requirement.module,
                    options: requirement
                        .marker
                        .map(|marker| format!("// {marker}"))
                        .into_iter()
                        .collect(),
                    requirement: requirement.version,
                })
                .collect(),
        })
    }

    #[inline]
    fn remove(&self, text: &str, name: &str) -> Result<String, Error> {
        dx_gomod::remove_require(text, name).map_err(|error| reworded(name, error))
    }

    #[inline]
    fn requirement(&self, version: &str) -> String {
        format!("v{version}")
    }

    #[inline]
    fn set_requirement(&self, text: &str, name: &str, requirement: &str) -> Result<String, Error> {
        dx_gomod::set_require_version(text, name, requirement)
            .map_err(|error| reworded(name, error))
    }
}
