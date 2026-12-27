//! What flows through the wires (`WireGraph`, `EnergyNetwork`): connectors joined by wires share one buffer.
//! What is pushed in during one tick can be pulled out in the next.

use glamx::IVec3;
use rapier3d_f64::glamx;
use std::collections::HashMap;
use std::sync::Mutex;

/// `EnergyNetwork`
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Net {
    pub inside: i32,
    pub outside: i32,
    /// What there was to pull at the start of the tick.
    pub held: i32,
    in_demand: i32,
    out_demand: i32,
    pulled: i32,
    /// Pulled in the whole last tick.
    pub used: i32,
    pub pushed: i32,
    members: i32,
}

impl Net {
    fn room(&self) -> i32 {
        let most = i64::from(self.members) * (i64::from(self.out_demand) + i64::from(self.in_demand) * 2 + 10);
        most.min(i64::from(crate::cfg::CRAFTS_NETWORK_BUFFER.get())) as i32
    }

    fn tick(&mut self) {
        std::mem::swap(&mut self.inside, &mut self.outside);
        self.held = self.outside;
        self.out_demand = std::mem::take(&mut self.in_demand);
        self.used = std::mem::take(&mut self.pulled);
        self.pushed = 0;
    }

    pub fn takes(&self, energy: i32) -> i32 {
        energy.min(self.room() - self.inside).max(0)
    }

    pub fn push(&mut self, energy: i32) -> i32 {
        let n = self.takes(energy);
        self.inside += n;
        self.pushed += n;
        n
    }

    pub fn demand(&mut self, energy: i32) -> i32 {
        self.in_demand = self.in_demand.saturating_add(energy);
        energy
    }

    pub fn pull(&mut self, energy: i32) -> i32 {
        let n = energy.min(self.outside).max(0);
        self.outside -= n;
        self.pulled += n;
        n
    }
}

/// The wires of one dimension. A connector whose chunk is not loaded stays part of it.
#[derive(Default)]
struct Graph {
    nodes: HashMap<IVec3, Vec<IVec3>>,
    net_of: HashMap<IVec3, usize>,
    nets: Vec<Net>,
    stale: bool,
}

impl Graph {
    fn rebuild(&mut self) {
        self.stale = false;
        let (old_of, old) = (std::mem::take(&mut self.net_of), std::mem::take(&mut self.nets));
        // What a network holds is split evenly between its connectors, the rest goes to the first one met.
        let mut left = old.clone();
        let mut cells: Vec<IVec3> = self.nodes.keys().copied().collect();
        cells.sort_by_key(|p| p.to_array());
        for start in cells {
            if self.net_of.contains_key(&start) {
                continue;
            }
            let (i, mut net, mut todo) = (self.nets.len(), Net::default(), vec![start]);
            self.net_of.insert(start, i);
            while let Some(p) = todo.pop() {
                net.members += 1;
                if let Some(&o) = old_of.get(&p) {
                    let (all, left) = (&old[o], &mut left[o]);
                    let n = all.members.max(1);
                    let first = left.members == all.members;
                    left.members -= 1;
                    let part = |v: i32| v / n + if first { v % n } else { 0 };
                    net.inside += part(all.inside);
                    net.outside += part(all.outside);
                    net.in_demand += part(all.in_demand);
                    net.out_demand += part(all.out_demand);
                }
                for &q in self.nodes.get(&p).into_iter().flatten() {
                    if self.nodes.contains_key(&q) && self.net_of.insert(q, i).is_none() {
                        todo.push(q);
                    }
                }
            }
            net.held = net.outside;
            self.nets.push(net);
        }
    }
}

static GRAPHS: Mutex<Option<HashMap<String, Graph>>> = Mutex::new(None);

fn graph<R>(dim: &str, f: impl FnOnce(&mut Graph) -> R) -> R {
    let mut all = GRAPHS.lock().unwrap_or_else(|e| e.into_inner());
    let all = all.get_or_insert_with(HashMap::new);
    if !all.contains_key(dim) {
        all.insert(dim.to_owned(), Graph::default());
    }
    f(all.get_mut(dim).unwrap())
}

pub(super) fn clear() {
    *GRAPHS.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// Once at the start of a tick.
pub(super) fn tick() {
    for g in GRAPHS.lock().unwrap_or_else(|e| e.into_inner()).iter_mut().flat_map(|a| a.values_mut()) {
        if g.stale {
            g.rebuild();
        }
        g.nets.iter_mut().for_each(Net::tick);
    }
}

/// The connector at `pos` has these wires.
pub(super) fn put(dim: &str, pos: IVec3, to: Vec<IVec3>) {
    graph(dim, |g| {
        if g.nodes.get(&pos) != Some(&to) {
            g.nodes.insert(pos, to);
            g.stale = true;
        }
    });
}

pub(super) fn remove(dim: &str, pos: IVec3) {
    graph(dim, |g| g.stale |= g.nodes.remove(&pos).is_some());
}

/// The network of a connector.
pub(super) fn with<R>(dim: &str, pos: IVec3, f: impl FnOnce(&mut Net) -> R) -> Option<R> {
    graph(dim, |g| {
        if g.stale {
            g.rebuild();
        }
        let i = *g.net_of.get(&pos)?;
        g.nets.get_mut(i).map(f)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn energy_waits_one_tick_and_splits_with_the_network() {
        let d = "test:wires";
        let (a, b, c) = (IVec3::ZERO, IVec3::X * 5, IVec3::X * 9);
        put(d, a, vec![b]);
        put(d, b, vec![a, c]);
        put(d, c, vec![b]);
        // Three connectors nobody asks: 10 each.
        assert_eq!(with(d, a, |n| n.push(100)), Some(30));
        assert_eq!(with(d, c, |n| n.pull(100)), Some(0));
        graph(d, |g| g.nets[0].tick());
        assert_eq!(with(d, c, |n| n.pull(6)), Some(6));
        // Asked for 50 in the last tick: 3 * (50 + 10) fit now.
        with(d, c, |n| n.demand(50));
        graph(d, |g| g.nets[0].tick());
        assert_eq!(with(d, a, |n| n.push(1000)), Some(180 - 24));
        // The middle one goes: nothing is lost but its own share.
        remove(d, b);
        put(d, a, vec![]);
        put(d, c, vec![]);
        let of = |p| with(d, p, |n| n.inside).unwrap();
        assert_eq!((of(a), of(c), with(d, b, |_| ())), (60, 60, None));
    }
}
