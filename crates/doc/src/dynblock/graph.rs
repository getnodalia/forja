//! A dynamic block's evaluation graph, to change it: its nodes (the block's parameters, grips and
//! actions) and the edges saying which follows which. A file writes both as linked lists by
//! position; they are read into plain lists here and the links worked out again when it is
//! written.

use super::{MAX_NODES, RawTag, section, sections};
use crate::Handle;
use crate::foreign::ForeignObject;

pub(super) fn tag(code: i32, value: impl Into<String>) -> RawTag {
    RawTag { code, value: value.into() }
}

#[derive(Clone, Debug, PartialEq)]
struct Node {
    id: i32,
    flags: i32,
    object: Handle,
}

/// `to` is worked out from `from` (both by position).
#[derive(Clone, Debug, PartialEq)]
struct Edge {
    from: usize,
    to: usize,
    flags: i32,
    /// How many of `to`'s values come from `from`.
    uses: i32,
    /// The edge the other way of a pair that follow each other (a lookup and its parameters).
    reverse: Option<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Graph {
    pub handle: Handle,
    /// Its groups before its first id: handle, owner, reactors.
    head: Vec<RawTag>,
    /// The highest id given so far (ids of nodes removed are not used again).
    last: i32,
    nodes: Vec<Node>,
    edges: Vec<Edge>,
}

/// Reads groups one by one, each only if it has the code asked for.
struct Exact<'a> {
    tags: &'a [RawTag],
    at: usize,
}

impl Exact<'_> {
    fn peek(&self, ahead: usize) -> Option<i32> {
        self.tags.get(self.at + ahead).map(|t| t.code)
    }
    fn int(&mut self, code: i32) -> Option<i64> {
        let t = self.tags.get(self.at).filter(|t| t.code == code)?;
        self.at += 1;
        t.value.trim().parse().ok()
    }
    fn handle(&mut self, code: i32) -> Option<Handle> {
        let t = self.tags.get(self.at).filter(|t| t.code == code)?;
        self.at += 1;
        Handle::parse_hex(&t.value)
    }
}

impl Graph {
    pub fn new(handle: Handle, owner: Handle) -> Graph {
        let head = vec![tag(5, handle.hex()), tag(330, owner.hex()), tag(100, "AcDbEvalGraph")];
        Graph { handle, head, last: 0, nodes: Vec::new(), edges: Vec::new() }
    }

    /// The graph object `o`, or why it can't be changed: damaged data is refused, not rewritten.
    pub fn read(o: &ForeignObject) -> Result<Graph, String> {
        let damaged = || "The block's dynamic data is damaged; it is kept as it is and can't be changed.".to_string();
        let at = o.tags.iter().position(|t| t.code == 100 && t.value.eq_ignore_ascii_case("AcDbEvalGraph")).ok_or_else(damaged)?;
        let head = o.tags.get(..=at).unwrap_or_default().to_vec();
        let mut c = Exact { tags: section(&sections(&o.tags), "AcDbEvalGraph"), at: 0 };
        let small = |v: Option<i64>| v.and_then(|v| i32::try_from(v).ok());
        let last = small(c.int(96)).ok_or_else(damaged)?;
        small(c.int(97)).ok_or_else(damaged)?;
        let mut g = Graph { handle: o.handle, head, last, nodes: Vec::new(), edges: Vec::new() };
        let mut places = std::collections::HashMap::new();
        while c.peek(0) == Some(91) {
            let place = c.int(91).ok_or_else(damaged)?;
            let flags = small(c.int(93)).ok_or_else(damaged)?;
            let id = small(c.int(95)).ok_or_else(damaged)?;
            let object = c.handle(360).ok_or_else(damaged)?;
            for _ in 0..4 {
                // An edge starts with 92 too, then 93.
                if c.peek(0) == Some(92) && c.peek(1) != Some(93) {
                    c.at += 1;
                }
            }
            if places.insert(place, g.nodes.len()).is_some() || g.nodes.len() >= MAX_NODES {
                return Err(damaged());
            }
            g.last = g.last.max(id);
            g.nodes.push(Node { id, flags, object });
        }
        let mut reverse = Vec::new();
        let mut ids = std::collections::HashMap::new();
        while c.peek(0) == Some(92) {
            let id = c.int(92).ok_or_else(damaged)?;
            let flags = small(c.int(93)).ok_or_else(damaged)?;
            let uses = small(c.int(94)).ok_or_else(damaged)?;
            let from = c.int(91).and_then(|p| places.get(&p)).copied().ok_or_else(damaged)?;
            let to = c.int(91).and_then(|p| places.get(&p)).copied().ok_or_else(damaged)?;
            for _ in 0..4 {
                c.int(92).ok_or_else(damaged)?;
            }
            reverse.push(c.int(92).ok_or_else(damaged)?);
            ids.insert(id, g.edges.len());
            g.edges.push(Edge { from, to, flags, uses, reverse: None });
        }
        if c.peek(0).is_some() {
            return Err(damaged());
        }
        for (e, r) in g.edges.iter_mut().zip(reverse) {
            e.reverse = ids.get(&r).copied();
        }
        Ok(g)
    }

    pub fn write(&self) -> ForeignObject {
        let mut tags = self.head.clone();
        tags.extend([tag(96, self.last.to_string()), tag(97, self.last.to_string())]);
        let id = |i: Option<usize>| tag(92, i.map_or("-1".to_string(), |i| i.to_string()));
        // Each node's edges in and out, in order.
        let mut ins: Vec<Vec<usize>> = vec![Vec::new(); self.nodes.len()];
        let mut outs = ins.clone();
        let mut places: Vec<(usize, usize)> = Vec::new();
        for (i, e) in self.edges.iter().enumerate() {
            let put = |lists: &mut Vec<Vec<usize>>, n: usize| {
                lists.get_mut(n).map_or(0, |l| {
                    l.push(i);
                    l.len() - 1
                })
            };
            places.push((put(&mut ins, e.to), put(&mut outs, e.from)));
        }
        for (i, n) in self.nodes.iter().enumerate() {
            tags.extend([tag(91, i.to_string()), tag(93, n.flags.to_string()), tag(95, n.id.to_string()), tag(360, n.object.hex())]);
            for l in [ins.get(i), outs.get(i)] {
                tags.push(id(l.and_then(|l| l.first()).copied()));
                tags.push(id(l.and_then(|l| l.last()).copied()));
            }
        }
        for (i, (e, (p_in, p_out))) in self.edges.iter().zip(&places).enumerate() {
            tags.extend([tag(92, i.to_string()), tag(93, e.flags.to_string()), tag(94, e.uses.to_string())]);
            tags.extend([tag(91, e.from.to_string()), tag(91, e.to.to_string())]);
            for (l, p) in [(ins.get(e.to), *p_in), (outs.get(e.from), *p_out)] {
                let at = |i: Option<usize>| id(i.and_then(|i| l?.get(i).copied()));
                tags.push(at(p.checked_sub(1)));
                tags.push(at(p.checked_add(1)));
            }
            tags.push(id(e.reverse));
        }
        ForeignObject { handle: self.handle, kind: "ACAD_EVALUATION_GRAPH".into(), tags }
    }

    fn place(&self, id: i32) -> Option<usize> {
        self.nodes.iter().position(|n| n.id == id)
    }

    pub fn object(&self, id: i32) -> Option<Handle> {
        self.nodes.iter().find(|n| n.id == id).map(|n| n.object)
    }

    /// A new node for `object`: its id.
    pub fn add(&mut self, object: Handle) -> Result<i32, String> {
        let id = self.last.checked_add(1).filter(|_| self.nodes.len() < MAX_NODES).ok_or("The block has too many parameters and actions.")?;
        self.last = id;
        self.nodes.push(Node { id, flags: 32, object });
        Ok(id)
    }

    /// `to` takes `uses` of its values from `from`.
    pub fn connect(&mut self, from: i32, to: i32, uses: i32) {
        if let (Some(from), Some(to)) = (self.place(from), self.place(to)) {
            self.edges.push(Edge { from, to, flags: 0, uses, reverse: None });
        }
    }

    /// `a` and `b` follow each other.
    pub fn connect_both(&mut self, a: i32, b: i32, uses: i32) {
        if let (Some(a), Some(b)) = (self.place(a), self.place(b)) {
            let i = self.edges.len();
            self.edges.push(Edge { from: a, to: b, flags: 4, uses, reverse: Some(i + 1) });
            self.edges.push(Edge { from: b, to: a, flags: 4, uses, reverse: Some(i) });
        }
    }

    /// Keep the edges `keep` says (by the ids of the nodes they join).
    pub fn retain_edges(&mut self, keep: impl Fn(i32, i32) -> bool) {
        let id = |i: usize| self.nodes.get(i).map_or(0, |n| n.id);
        let kept: Vec<bool> = self.edges.iter().map(|e| keep(id(e.from), id(e.to))).collect();
        self.renumber_edges(&kept);
    }

    fn renumber_edges(&mut self, kept: &[bool]) {
        let mut next = 0;
        let new: Vec<Option<usize>> = kept
            .iter()
            .map(|k| {
                next += usize::from(*k);
                k.then(|| next - 1)
            })
            .collect();
        let mut i = 0;
        self.edges.retain(|_| {
            i += 1;
            kept.get(i - 1).copied().unwrap_or(false)
        });
        for e in &mut self.edges {
            e.reverse = e.reverse.and_then(|r| new.get(r).copied().flatten());
        }
    }

    /// Remove node `id` and its edges.
    pub fn remove(&mut self, id: i32) {
        let Some(at) = self.place(id) else { return };
        self.retain_edges(|a, b| a != id && b != id);
        self.nodes.remove(at);
        for e in &mut self.edges {
            e.from -= usize::from(e.from > at);
            e.to -= usize::from(e.to > at);
        }
    }

    /// The same graph with its objects' handles changed by `map` (a copy).
    pub fn renamed(mut self, handle: Handle, owner: Handle, map: impl Fn(Handle) -> Handle) -> Graph {
        for n in &mut self.nodes {
            n.object = map(n.object);
        }
        Graph { head: Graph::new(handle, owner).head, handle, ..self }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The links AutoCAD wrote in a drawing of its own (a distance with two grips and a scale
    /// action): per node its first and last edge in and out, per edge the ones before and after
    /// it into the same node and out of the same node.
    #[test]
    fn links_are_the_ones_autocad_writes() {
        let mut g = Graph::new(Handle(0x100), Handle(0x99));
        for i in 0..8 {
            g.add(Handle(0x200 + i)).unwrap();
        }
        for (from, to, uses) in [(1, 3, 1), (1, 4, 1), (2, 1, 2), (1, 6, 1), (1, 7, 1), (5, 1, 2), (1, 8, 5)] {
            g.connect(from, to, uses);
        }
        let o = g.write();
        let at = o.tags.iter().position(|t| t.code == 91).unwrap();
        let v: Vec<&str> = o.tags[at..].iter().map(|t| t.value.as_str()).collect();
        assert_eq!(v[..8], ["0", "32", "1", "200", "2", "5", "0", "6"]);
        assert_eq!(v[8..16], ["1", "32", "2", "201", "-1", "-1", "2", "2"]);
        let edges: Vec<String> = v[64..].chunks(10).map(|c| c.join(" ")).collect();
        assert_eq!(
            edges,
            [
                "0 0 1 0 2 -1 -1 -1 1 -1",
                "1 0 1 0 3 -1 -1 0 3 -1",
                "2 0 2 1 0 -1 5 -1 -1 -1",
                "3 0 1 0 5 -1 -1 1 4 -1",
                "4 0 1 0 6 -1 -1 3 6 -1",
                "5 0 2 4 0 2 -1 -1 -1 -1",
                "6 0 5 0 7 -1 -1 4 -1 -1",
            ]
        );
        assert_eq!(Graph::read(&o).unwrap(), g);
    }

    #[test]
    fn removing_a_node_drops_its_edges_and_keeps_pairs_together() {
        let mut g = Graph::new(Handle(1), Handle(2));
        for i in 0..4 {
            g.add(Handle(10 + i)).unwrap();
        }
        g.connect(1, 2, 1);
        g.connect_both(3, 4, 1);
        g.remove(1);
        assert_eq!(g.object(1), None);
        let again = Graph::read(&g.write()).unwrap();
        assert_eq!(again, g);
        assert_eq!((g.edges.len(), g.edges[0].reverse, g.edges[1].reverse), (2, Some(1), Some(0)));
        assert_eq!((g.edges[0].from, g.edges[0].to), (1, 2));
        assert_eq!(g.add(Handle(20)).unwrap(), 5, "ids are not used again");
    }

    #[test]
    fn a_damaged_graph_is_refused() {
        let mut g = Graph::new(Handle(1), Handle(2));
        g.add(Handle(10)).unwrap();
        g.add(Handle(11)).unwrap();
        g.connect(1, 2, 1);
        let o = g.write();
        for i in 3..o.tags.len() {
            let mut bad = o.clone();
            bad.tags[i].value = "x".into();
            let _ = Graph::read(&bad);
            bad.tags.truncate(i);
            let _ = Graph::read(&bad);
        }
        let mut bad = o.clone();
        let at = bad.tags.iter().rposition(|t| t.code == 91).unwrap();
        bad.tags[at].value = "7".into();
        assert!(Graph::read(&bad).is_err());
    }
}
