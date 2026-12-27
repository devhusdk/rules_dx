use crate::lock_hubs::joined;
use std::path::Path;

pub(crate) const GO_WORK: &str = "go.work";

#[derive(Debug, Default, Eq, PartialEq)]
pub(crate) struct GoWork {
    pub(crate) folders: Vec<String>,
    pub(crate) outside: Option<String>,
}

pub(crate) fn read_go_work(rel: &str, text: &str) -> Result<GoWork, String> {
    let dir = rel.rsplit_once('/').map_or("", |(dir, _)| dir);
    let mut work = GoWork::default();
    for used in dx_gomod::parse_work(text)? {
        let absolute = used.starts_with('/') || Path::new(&used).is_absolute();
        let folder = joined(dir, &used).filter(|_| !absolute);
        work.folders.extend(folder);
        if absolute || used.split('/').any(|part| part == "..") {
            work.outside = work.outside.or(Some(used));
        }
    }
    Ok(work)
}
