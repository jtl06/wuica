//! Which loads of a recognized store get their value from the renamer (`mayBeMemRenamed`: `memRenamingAddressForms`,
//! `memRenamingLatestStore`, `memRenamingMaxStores`). The simulator and the static latency graph ask the same questions.

use crate::config::UArchConfig;
use crate::decoded::MemAddr;
use crate::model::Instr;

/// `memRenamingAddressForms`: the addresses of the load and the store for which the renamer finds the store
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AddressForms {
    /// 'all'
    All,
    /// 'noIndexedRMW': not a load of a read-modify-write instruction with an index register
    NoIndexedRmw,
    /// 'baseDisp': only a base register and a displacement, in the load and in the store
    BaseDisp,
    /// 'noIndex': a base register and a displacement or only a displacement (not relative to RIP), in the load and in the store
    NoIndex,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct RenameConditions {
    forms: AddressForms,
    latest_store: bool,
    max_stores: Option<u64>,
}

fn is_base_disp(m: &MemAddr) -> bool {
    m.index.is_none() && m.base.as_deref().is_some_and(|b| b != "RIP")
}

fn has_no_index(m: &MemAddr) -> bool {
    m.index.is_none() && m.base.as_deref() != Some("RIP")
}

impl RenameConditions {
    pub fn new(config: &UArchConfig) -> RenameConditions {
        RenameConditions {
            forms: match config.mem_renaming_address_forms.as_str() {
                "baseDisp" => AddressForms::BaseDisp,
                "noIndex" => AddressForms::NoIndex,
                "noIndexedRMW" => AddressForms::NoIndexedRmw,
                _ => AddressForms::All,
            },
            latest_store: config.mem_renaming_latest_store,
            max_stores: config.mem_renaming_max_stores,
        }
    }

    /// whether every address form is allowed
    pub fn all_forms(&self) -> bool {
        self.forms == AddressForms::All
    }

    /// whether the address form lets a load be renamed
    pub fn load_form_allowed(&self, load: &Instr, address: &MemAddr) -> bool {
        match self.forms {
            AddressForms::All => true,
            AddressForms::NoIndexedRmw => load.output_mem_operands.is_empty() || address.index.is_none(),
            AddressForms::BaseDisp => is_base_disp(address),
            AddressForms::NoIndex => has_no_index(address),
        }
    }

    /// whether the address form lets the loads of a store be renamed
    pub fn store_form_allowed(&self, address: &MemAddr) -> bool {
        match self.forms {
            AddressForms::BaseDisp => is_base_disp(address),
            AddressForms::NoIndex => has_no_index(address),
            _ => true,
        }
    }

    /// `is_latest_store`: the store instruction was not executed again between the store and the load; `n_stores_between`: the number of
    /// stores between them
    pub fn order_allowed(&self, is_latest_store: bool, n_stores_between: u64) -> bool {
        (is_latest_store || !self.latest_store) && self.max_stores.is_none_or(|max| n_stores_between <= max)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::tests::config_with;

    /// `memRenamingAddressForms`
    #[test]
    fn address_forms_of_the_stores() {
        let address = |base: Option<&str>, index: Option<&str>| MemAddr {
            base: base.map(str::to_string),
            index: index.map(str::to_string),
            scale: index.map(|_| 4),
            disp: Some(64),
        };
        let base_disp = address(Some("RSP"), None);
        let disp = address(None, None);
        let rip = address(Some("RIP"), None);
        let indexed = address(Some("RAX"), Some("RCX"));
        for (forms, allowed) in [
            ("all", [true, true, true, true]),
            ("noIndexedRMW", [true, true, true, true]),
            ("baseDisp", [true, false, false, false]),
            ("noIndex", [true, true, false, false]),
        ] {
            let conditions = RenameConditions::new(&config_with(serde_json::json!({ "memRenamingAddressForms": forms })));
            assert_eq!([&base_disp, &disp, &rip, &indexed].map(|a| conditions.store_form_allowed(a)), allowed, "{forms}");
        }
    }
}
