//! The symbolic part of a linear form: a set of (symbol, coefficient) terms with coefficients modulo 2^64 that are not 0.
//!
//! Each distinct set has one number ([`Terms`]), so that comparing two sets, which the simulator does for every address, compares two
//! integers. A single symbol with coefficient 1 (every new value) is its own number and takes no memory. The other sets are nodes of
//! binary tries over the symbol numbers (Patricia tries: the shape depends only on the symbols), and equal subtrees are stored once.
//! A pointer that a different unknown value is added to in every iteration has one more term each time; its set shares all but a few
//! nodes with the previous one, where a list per value would take quadratic time and memory.

use crate::fasthash::LookupMap;

/// A set of terms: equal sets have equal numbers (within one [`TermTable`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Terms(u32);

/// A symbol: an unknown value. The lowest bit says whether the value is known to fit into 32 bits (`symbols32`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Symbol(u32);

/// the lowest two bits of a [`Terms`]: the number of a branch node, of a leaf node, or a symbol (with coefficient 1)
const BRANCH: u32 = 0;
const LEAF: u32 = 1;
const SYMBOL: u32 = 2;

#[derive(Clone, Copy)]
struct Branch {
    /// the terms whose symbol has `bit` clear and set
    left: Terms,
    right: Terms,
    /// the highest bit in which the symbols differ
    bit: u32,
    /// one of the symbols (for the bits above `bit`)
    symbol: u32,
}

#[derive(Default)]
pub(crate) struct TermTable {
    /// the number of symbols
    n_symbols: u32,
    /// (branch 0 stands for the empty set)
    branches: Vec<Branch>,
    branch_ids: LookupMap<(Terms, Terms), Terms>,
    /// (symbol, coefficient): terms with a coefficient other than 1
    leaves: Vec<(u32, u64)>,
    leaf_ids: LookupMap<(u32, u64), Terms>,
    /// results of [`TermTable::add`] for two branches and of [`TermTable::mul`] for a branch, so that values that share most of their
    /// terms with earlier ones are not walked again
    sums: LookupMap<(Terms, Terms), Terms>,
    products: LookupMap<(Terms, i64), Terms>,
}

impl Terms {
    /// the empty set (a constant)
    pub const NONE: Terms = Terms(BRANCH);
    /// not the number of a set
    pub const UNKNOWN: Terms = Terms(u32::MAX);

    #[inline]
    fn index(self) -> usize {
        (self.0 >> 2) as usize
    }

    /// the symbol if the value is one symbol (with coefficient 1)
    #[inline]
    pub fn as_symbol(self) -> Option<Symbol> {
        (self.0 & 3 == SYMBOL).then_some(Symbol(self.0 >> 2))
    }
}

impl Symbol {
    #[inline]
    pub fn is_32_bit(self) -> bool {
        self.0 & 1 != 0
    }

    #[inline]
    pub fn terms(self) -> Terms {
        Terms(self.0 << 2 | SYMBOL)
    }
}

fn number(n: usize, kind: u32) -> Terms {
    assert!(n < 1 << 30, "more than 2^30 terms of one kind");
    Terms((n as u32) << 2 | kind)
}

impl TermTable {
    pub fn new() -> TermTable {
        let mut t = TermTable::default();
        t.branches.push(Branch { left: Terms::NONE, right: Terms::NONE, bit: 0, symbol: 0 });
        t
    }

    /// a new symbol
    #[inline]
    pub fn fresh(&mut self, is_32_bit: bool) -> Symbol {
        assert!(self.n_symbols < 1 << 29, "more than 2^29 symbols");
        let s = Symbol(self.n_symbols << 1 | is_32_bit as u32);
        self.n_symbols += 1;
        s
    }

    fn leaf(&mut self, symbol: u32, coefficient: u64) -> Terms {
        match coefficient {
            0 => Terms::NONE,
            1 => Symbol(symbol).terms(),
            _ => {
                let new = number(self.leaves.len(), LEAF);
                let id = *self.leaf_ids.entry((symbol, coefficient)).or_insert(new);
                if id == new {
                    self.leaves.push((symbol, coefficient));
                }
                id
            }
        }
    }

    /// the set of a node whose symbols differ in `bit` (either side can be empty)
    fn branch(&mut self, left: Terms, right: Terms, bit: u32, symbol: u32) -> Terms {
        if left == Terms::NONE {
            return right;
        }
        if right == Terms::NONE {
            return left;
        }
        let new = number(self.branches.len(), BRANCH);
        let id = *self.branch_ids.entry((left, right)).or_insert(new);
        if id == new {
            self.branches.push(Branch { left, right, bit, symbol });
        }
        id
    }

    /// the symbol and the coefficient of a set that is not a branch
    fn as_leaf(&self, t: Terms) -> (u32, u64) {
        if t.0 & 3 == SYMBOL {
            (t.0 >> 2, 1)
        } else {
            self.leaves[t.index()]
        }
    }

    /// (the branch bit, or 0 for a single term; one of its symbols)
    fn span(&self, t: Terms) -> (u32, u32) {
        if t.0 & 3 == BRANCH {
            let b = &self.branches[t.index()];
            (b.bit, b.symbol)
        } else {
            (0, self.as_leaf(t).0)
        }
    }

    /// `a + b`
    pub fn add(&mut self, a: Terms, b: Terms) -> Terms {
        if a == Terms::NONE {
            return b;
        }
        if b == Terms::NONE {
            return a;
        }
        let ((bit_a, sym_a), (bit_b, sym_b)) = (self.span(a), self.span(b));
        if bit_a == 0 && bit_b == 0 && sym_a == sym_b {
            let c = self.as_leaf(a).1.wrapping_add(self.as_leaf(b).1);
            return self.leaf(sym_a, c);
        }
        let differing = sym_a ^ sym_b;
        let top = if differing == 0 { 0 } else { 1 << (31 - differing.leading_zeros()) };
        if top > bit_a.max(bit_b) {
            // no common symbols: the two sets become the two sides
            return if sym_a & top == 0 { self.branch(a, b, top, sym_a) } else { self.branch(b, a, top, sym_a) };
        }
        if bit_a == bit_b {
            let key = if a.0 <= b.0 { (a, b) } else { (b, a) };
            if let Some(&sum) = self.sums.get(&key) {
                return sum;
            }
            let (x, y) = (self.branches[a.index()], self.branches[b.index()]);
            let left = self.add(x.left, y.left);
            let right = self.add(x.right, y.right);
            let sum = self.branch(left, right, bit_a, sym_a);
            self.sums.insert(key, sum);
            return sum;
        }
        // the smaller set goes to one side of the larger one
        let (large, small, sym) = if bit_a > bit_b { (a, b, sym_b) } else { (b, a, sym_a) };
        let l = self.branches[large.index()];
        let (left, right) =
            if sym & l.bit == 0 { (self.add(l.left, small), l.right) } else { (l.left, self.add(l.right, small)) };
        self.branch(left, right, l.bit, l.symbol)
    }

    /// `factor * a`
    pub fn mul(&mut self, a: Terms, factor: i64) -> Terms {
        if factor == 1 || a == Terms::NONE {
            return a;
        }
        if a.0 & 3 != BRANCH {
            let (symbol, c) = self.as_leaf(a);
            return self.leaf(symbol, c.wrapping_mul(factor as u64));
        }
        if let Some(&product) = self.products.get(&(a, factor)) {
            return product;
        }
        let b = self.branches[a.index()];
        let left = self.mul(b.left, factor);
        let right = self.mul(b.right, factor);
        let product = self.branch(left, right, b.bit, b.symbol);
        self.products.insert((a, factor), product);
        product
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeMap, HashMap};

    type Model = BTreeMap<u32, u64>;

    fn model_add(a: &Model, b: &Model, factor: i64) -> Model {
        let mut r = a.clone();
        for (&s, &c) in b {
            let e = r.entry(s).or_insert(0);
            *e = e.wrapping_add(c.wrapping_mul(factor as u64));
        }
        r.retain(|_, c| *c != 0);
        r
    }

    /// sums and products of random sets have equal numbers if and only if the reference's sorted lists are equal
    #[test]
    fn equal_sets_have_equal_numbers() {
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        let mut random = |n: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 20) % n
        };
        for round in 0..40 {
            let mut t = TermTable::new();
            let mut pool: Vec<(Terms, Model)> = vec![(Terms::NONE, Model::new())];
            let mut number_of: HashMap<Model, Terms> = HashMap::from([(Model::new(), Terms::NONE)]);
            let mut model_of: HashMap<Terms, Model> = HashMap::from([(Terms::NONE, Model::new())]);
            for step in 0..600 {
                let (terms, model) = if step < 4 || random(4) == 0 {
                    let s = t.fresh(random(2) == 0);
                    (s.terms(), Model::from([(s.0, 1)]))
                } else {
                    // (recent values more often: chains of sums)
                    let n = pool.len() as u64;
                    let mut pick = || if random(2) == 0 { n - 1 - random(n.min(4)) } else { random(n) } as usize;
                    let (a, b) = (pick(), pick());
                    let factor = [1, 1, 1, -1, 2, 4, 8, 1 << 62][random(8) as usize];
                    let scaled = t.mul(pool[b].0, factor);
                    (t.add(pool[a].0, scaled), model_add(&pool[a].1, &pool[b].1, factor))
                };
                assert_eq!(*number_of.entry(model.clone()).or_insert(terms), terms, "round {round}: one set, two numbers");
                assert_eq!(*model_of.entry(terms).or_insert_with(|| model.clone()), model, "round {round}: two sets, one number");
                pool.push((terms, model));
            }
        }
    }

    #[test]
    fn a_sum_of_many_unknown_values_stays_small() {
        let mut t = TermTable::new();
        let mut p = t.fresh(false).terms();
        let n = 20_000;
        for _ in 0..n {
            let s = t.fresh(false).terms();
            p = t.add(p, s);
            let scaled = t.mul(p, 8);
            t.add(scaled, s);
        }
        // about 3 * log2(n) nodes per value at most, not n
        assert!(t.branches.len() < 60 * n, "{} nodes for {n} sums", t.branches.len());
    }
}
