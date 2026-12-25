//! The `portData` dicts: which port combinations the uops of an instruction can use, and how many uops use each.

use crate::data::{ArchData, PortData};
use crate::fasthash::FastMap;

/// A `portData` dict of one call: (ports, number of uops) in the order of the Python dict. The operations of the dict are
/// [`dict_shift_remove`], [`dict_insert`], [`port_add`], [`replace_ports`] and [`move_one_uop`].
pub(super) type Dict = Vec<(String, i64)>;

/// `del d[key]` (`IndexMap::shift_remove`: the other items keep their order)
fn dict_shift_remove(dict: &mut Dict, key: &str) {
    if let Some(i) = dict.iter().position(|(k, _)| k == key) {
        dict.remove(i);
    }
}

/// `d[key] = value`: an existing key keeps its position
pub(super) fn dict_insert(dict: &mut Dict, key: String, value: i64) {
    match dict.iter_mut().find(|(k, _)| *k == key) {
        Some((_, v)) => *v = value,
        None => dict.push((key, value)),
    }
}

/// A dict object: one of the instruction table (as long as it is not changed: it is copied when it is first changed, so that
/// changes stay within this call), or one of this call.
enum Slot<'a> {
    Table(&'a PortData),
    Own(Dict),
}

/// The dict objects that the `portData` attributes refer to during the main loop of `getInstructions`: those of the instruction
/// table and those created by the code.
pub(super) struct PortDicts<'a> {
    pub(super) data: &'a ArchData,
    dicts: Vec<Slot<'a>>,
    /// (index of the perfData element, variant) -> index in `dicts`
    table: FastMap<(usize, PortVariant), usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum PortVariant {
    Base,
    SameReg,
    Indexed,
}

impl<'a> PortDicts<'a> {
    pub(super) fn new(data: &'a ArchData) -> Self {
        PortDicts { data, dicts: Vec::new(), table: FastMap::default() }
    }

    /// the dict object `perfData[key]` of the table, if the key exists
    pub(super) fn table_dict(&mut self, perf_idx: usize, variant: PortVariant) -> Option<usize> {
        if let Some(&id) = self.table.get(&(perf_idx, variant)) {
            return Some(id);
        }
        let data = self.data;
        let perf = &data.perf_data[perf_idx];
        let dict = match variant {
            PortVariant::Base => perf.ports.as_ref(),
            PortVariant::SameReg => perf.ports_sr.as_ref(),
            PortVariant::Indexed => perf.ports_i.as_ref(),
        }?;
        self.dicts.push(Slot::Table(dict));
        let id = self.dicts.len() - 1;
        self.table.insert((perf_idx, variant), id);
        Some(id)
    }

    pub(super) fn new_dict(&mut self, dict: Dict) -> usize {
        self.dicts.push(Slot::Own(dict));
        self.dicts.len() - 1
    }

    /// a copy of the items of a dict object
    pub(super) fn items(&self, id: usize) -> Dict {
        match &self.dicts[id] {
            Slot::Table(d) => d.iter().map(|(p, n)| (p.clone(), *n)).collect(),
            Slot::Own(d) => d.clone(),
        }
    }

    /// `dict(d)`
    pub(super) fn copy(&mut self, id: usize) -> usize {
        let dict = self.items(id);
        self.new_dict(dict)
    }

    /// the first key of a dict object
    pub(super) fn first_key(&self, id: usize) -> Option<&str> {
        match &self.dicts[id] {
            Slot::Table(d) => d.keys().next().map(|k| k.as_str()),
            Slot::Own(d) => d.first().map(|(k, _)| k.as_str()),
        }
    }

    pub(super) fn is_empty(&self, id: usize) -> bool {
        match &self.dicts[id] {
            Slot::Table(d) => d.is_empty(),
            Slot::Own(d) => d.is_empty(),
        }
    }

    /// whether a key of a dict object has the property
    pub(super) fn any_key(&self, id: usize, property: impl Fn(&str) -> bool) -> bool {
        match &self.dicts[id] {
            Slot::Table(d) => d.keys().any(|p| property(p)),
            Slot::Own(d) => d.iter().any(|(p, _)| property(p)),
        }
    }

    /// the dict object, to be changed
    pub(super) fn get_mut(&mut self, id: usize) -> &mut Dict {
        if let Slot::Table(_) = self.dicts[id] {
            let items = self.items(id);
            self.dicts[id] = Slot::Own(items);
        }
        match &mut self.dicts[id] {
            Slot::Own(d) => d,
            Slot::Table(_) => unreachable!(),
        }
    }
}

/// `d[key] = d.get(key, 0) + n`
pub(super) fn port_add(dict: &mut Dict, key: &str, n: i64) {
    match dict.iter_mut().find(|(k, _)| k == key) {
        Some((_, v)) => *v += n,
        None => dict.push((key.to_string(), n)),
    }
}

/// Gives the uops of each port combination for which `applies` is true the ports `new_ports(combination)` instead. As in the Python
/// loops (`for p, u in list(portData.items()): ... del portData[p]; portData[newP] = portData.get(newP, 0) + u`), a new combination goes
/// to the end of the dict, or is added to an equal one.
pub(super) fn replace_ports(dict: &mut Dict, applies: impl Fn(&str) -> bool, new_ports: impl Fn(&str) -> String) {
    if !dict.iter().any(|(pc, _)| applies(pc)) {
        return;
    }
    let items: Dict = dict.clone();
    for (pc, n) in items {
        if applies(&pc) {
            dict_shift_remove(dict, &pc);
            port_add(dict, &new_ports(&pc), n);
        }
    }
}

/// Gives one uop of the port combination at position `i` the ports `new_ports` instead. (As in the Python loops, the uops that stay go
/// to the end of the dict, before the new combination.)
pub(super) fn move_one_uop(dict: &mut Dict, i: usize, new_ports: &str) {
    let (pc, n) = dict.remove(i);
    if n > 1 {
        dict_insert(dict, pc, n - 1);
    }
    port_add(dict, new_ports, 1);
}

/// `set(pc) <= set(ports)`
pub(super) fn within(pc: &str, ports: &str) -> bool {
    pc.chars().all(|p| ports.contains(p))
}
