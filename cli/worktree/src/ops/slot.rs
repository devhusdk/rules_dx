use crate::WorktreeError;
use crate::fingerprint::fingerprint;
use crate::host::{Host, OutputBase};
use crate::keep::{Keep, keep_on_reuse};
use crate::pool::{Pool, Record};
use std::borrow::Cow;

use super::release::{bases_of, teardown};
use super::trash::Trash;
use super::{IN_USE, Leftover, Teardown, skip_reason};

#[must_use]
#[inline]
pub fn size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let shift_of = |index: usize| u32::try_from(index).unwrap_or(0).saturating_mul(10);
    let unit = UNITS
        .iter()
        .enumerate()
        .skip(1)
        .take_while(|&(index, _)| bytes.checked_shr(shift_of(index)).unwrap_or(0) > 0)
        .count();
    if unit == 0 {
        return format!("{bytes} B");
    }
    let unit_size = 1u128.checked_shl(shift_of(unit)).unwrap_or(1);
    let scaled = u128::from(bytes).saturating_mul(10);
    let whole = scaled.div_euclid(unit_size);
    let twice = scaled.rem_euclid(unit_size).saturating_mul(2);
    let round_up = twice > unit_size || (twice == unit_size && whole.rem_euclid(2) == 1);
    let tenths = whole.saturating_add(u128::from(round_up));
    format!(
        "{}.{} {}",
        tenths.div_euclid(10),
        tenths.rem_euclid(10),
        UNITS.get(unit).copied().unwrap_or_default()
    )
}

pub(super) fn given_up(pool: &Pool, host: &dyn Host, record: &Record) -> bool {
    record.given_up.is_some()
        && record.given_up == fingerprint(host, &pool.slot_path(record.slot), &[])
}

pub(super) fn delete_slot(
    pool: &Pool,
    host: &dyn Host,
    slot: u32,
    bases: &[OutputBase],
    trash: Option<&Trash>,
    consent: Option<&Record>,
) -> Result<Leftover, WorktreeError> {
    let Ok(Some(_quiet)) = pool.try_quiet(slot) else {
        return Ok(Leftover {
            bases: Vec::new(),
            slot: Some(Cow::Borrowed("busy")),
        });
    };
    let path = pool.slot_path(slot);
    let broken = pool.record(slot).is_some_and(|record| record.health.broken);
    let guard = || {
        if consent.is_some_and(|record| given_up(pool, host, record)) {
            return None;
        }
        keep_on_reuse(host, &pool.main, &path)
            .filter(|kept| !(broken && *kept == Keep::NoCheckout))
            .map(Keep::reason)
    };
    let (gone, stuck) = match teardown(pool, host, &path, bases_of(bases, &path), &guard, trash)? {
        Teardown::Done { gone, stuck } => (gone, stuck),
        Teardown::InUse => {
            return Ok(Leftover {
                bases: Vec::new(),
                slot: Some(Cow::Borrowed(IN_USE)),
            });
        }
        Teardown::Kept(reason) => {
            return Ok(Leftover {
                bases: Vec::new(),
                slot: Some(Cow::Borrowed(reason)),
            });
        }
    };
    let Some(reason) = skip_reason(gone.map(|()| true)) else {
        pool.remove(slot);
        return Ok(Leftover {
            bases: stuck,
            slot: None,
        });
    };
    mark_broken(pool, slot);
    Ok(Leftover {
        bases: Vec::new(),
        slot: Some(reason),
    })
}

pub(super) fn mark_broken(pool: &Pool, slot: u32) {
    let Some(mut record) = pool.record(slot) else {
        return;
    };
    record.health.broken = true;
    if pool.write(&record).is_err() {
        pool.remove(slot);
    }
}
