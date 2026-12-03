use dx_bep::{Foreign, OutputAccount, OutputEvents};
use dx_exec_core::common::own_account;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::Path;

pub(crate) struct Walk {
    events: OutputEvents,
    accounts: RefCell<BTreeMap<String, Option<OutputAccount>>>,
}

impl Walk {
    pub(crate) fn new(events: OutputEvents) -> Self {
        Walk {
            events,
            accounts: RefCell::new(BTreeMap::new()),
        }
    }

    pub(crate) fn account(
        &self,
        group: &str,
        workspace: &Path,
        foreign: &Foreign,
    ) -> Result<OutputAccount, dx_error::DxError> {
        let mut accounts = self.accounts.borrow_mut();
        let unshared = *foreign == Foreign::default() && !accounts.contains_key(group);
        if unshared {
            return own_account(&self.events, group, workspace, foreign);
        }
        let everything = accounts.entry(group.to_owned()).or_insert_with(|| {
            own_account(&self.events, group, workspace, &Foreign::default()).ok()
        });
        match everything {
            Some(everything) => Ok(everything.without(foreign)),
            None => own_account(&self.events, group, workspace, foreign),
        }
    }
}
