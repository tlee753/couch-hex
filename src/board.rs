//! Board generation: 19 pointy-top hexes (radius 2), with shared vertices,
//! edges and coastal ports precomputed so the client only has to draw.

use rand::seq::SliceRandom;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Resource {
    Wood,
    Brick,
    Wool,
    Grain,
    Ore,
}

impl Resource {
    pub const ALL: [Resource; 5] = [
        Resource::Wood,
        Resource::Brick,
        Resource::Wool,
        Resource::Grain,
        Resource::Ore,
    ];

    pub fn idx(self) -> usize {
        self as usize
    }

    pub fn name(self) -> &'static str {
        match self {
            Resource::Wood => "wood",
            Resource::Brick => "brick",
            Resource::Wool => "wool",
            Resource::Grain => "grain",
            Resource::Ore => "ore",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Terrain {
    Forest,
    Hills,
    Pasture,
    Fields,
    Mountains,
    Desert,
}

impl Terrain {
    pub fn resource(self) -> Option<Resource> {
        match self {
            Terrain::Forest => Some(Resource::Wood),
            Terrain::Hills => Some(Resource::Brick),
            Terrain::Pasture => Some(Resource::Wool),
            Terrain::Fields => Some(Resource::Grain),
            Terrain::Mountains => Some(Resource::Ore),
            Terrain::Desert => None,
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Hex {
    pub x: f64,
    pub y: f64,
    pub terrain: Terrain,
    pub number: Option<u8>,
    pub vertices: [usize; 6],
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Vertex {
    pub x: f64,
    pub y: f64,
    pub hexes: Vec<usize>,
    pub neighbors: Vec<usize>,
    pub edges: Vec<usize>,
    pub port: Option<usize>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Edge {
    pub a: usize,
    pub b: usize,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Port {
    /// `None` is a generic 3:1 port.
    pub resource: Option<Resource>,
    pub ratio: u32,
    pub vertices: [usize; 2],
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Board {
    pub hexes: Vec<Hex>,
    pub vertices: Vec<Vertex>,
    pub edges: Vec<Edge>,
    pub ports: Vec<Port>,
}

impl Board {
    pub fn other_end(&self, edge: usize, v: usize) -> usize {
        let e = &self.edges[edge];
        if e.a == v { e.b } else { e.a }
    }
}

fn adjacent(a: (i32, i32), b: (i32, i32)) -> bool {
    let dq = a.0 - b.0;
    let dr = a.1 - b.1;
    dq.abs() + dr.abs() + (dq + dr).abs() == 2
}

pub fn generate() -> Board {
    let mut rng = rand::rng();

    let mut coords = Vec::new();
    for r in -2i32..=2 {
        for q in -2i32..=2 {
            if (q + r).abs() <= 2 {
                coords.push((q, r));
            }
        }
    }

    let mut terrains = Vec::new();
    for (t, n) in [
        (Terrain::Forest, 4),
        (Terrain::Pasture, 4),
        (Terrain::Fields, 4),
        (Terrain::Hills, 3),
        (Terrain::Mountains, 3),
        (Terrain::Desert, 1),
    ] {
        terrains.extend(std::iter::repeat_n(t, n));
    }
    terrains.shuffle(&mut rng);

    // Deal number tokens, re-shuffling until no two 6/8s touch.
    let hot = |n: Option<u8>| matches!(n, Some(6 | 8));
    let numbers: Vec<Option<u8>> = loop {
        let mut pool = vec![2u8, 3, 3, 4, 4, 5, 5, 6, 6, 8, 8, 9, 9, 10, 10, 11, 11, 12];
        pool.shuffle(&mut rng);
        let mut it = pool.into_iter();
        let assigned: Vec<Option<u8>> = terrains
            .iter()
            .map(|t| if *t == Terrain::Desert { None } else { it.next() })
            .collect();
        let ok = (0..coords.len()).all(|i| {
            !hot(assigned[i])
                || (0..coords.len())
                    .all(|j| j == i || !adjacent(coords[i], coords[j]) || !hot(assigned[j]))
        });
        if ok {
            break assigned;
        }
    };

    // Hexes and their (deduplicated) corner vertices.
    let mut vmap: HashMap<(i64, i64), usize> = HashMap::new();
    let mut vertices: Vec<Vertex> = Vec::new();
    let mut hexes = Vec::new();
    for (i, &(q, r)) in coords.iter().enumerate() {
        let cx = 3f64.sqrt() * (q as f64 + r as f64 / 2.0);
        let cy = 1.5 * r as f64;
        let mut vs = [0usize; 6];
        for (k, slot) in vs.iter_mut().enumerate() {
            let a = (60.0 * k as f64 - 30.0).to_radians();
            let (x, y) = (cx + a.cos(), cy + a.sin());
            let key = ((x * 1000.0).round() as i64, (y * 1000.0).round() as i64);
            let id = *vmap.entry(key).or_insert_with(|| {
                vertices.push(Vertex {
                    x,
                    y,
                    hexes: vec![],
                    neighbors: vec![],
                    edges: vec![],
                    port: None,
                });
                vertices.len() - 1
            });
            vertices[id].hexes.push(i);
            *slot = id;
        }
        hexes.push(Hex {
            x: cx,
            y: cy,
            terrain: terrains[i],
            number: numbers[i],
            vertices: vs,
        });
    }

    // Edges; an edge on only one hex is coastline.
    let mut emap: HashMap<(usize, usize), usize> = HashMap::new();
    let mut edges = Vec::new();
    let mut ecount = Vec::new();
    for h in &hexes {
        for k in 0..6 {
            let (a, b) = (h.vertices[k], h.vertices[(k + 1) % 6]);
            let key = (a.min(b), a.max(b));
            match emap.get(&key) {
                Some(&e) => ecount[e] += 1,
                None => {
                    emap.insert(key, edges.len());
                    edges.push(Edge { a: key.0, b: key.1 });
                    ecount.push(1);
                }
            }
        }
    }
    for (i, e) in edges.iter().enumerate() {
        vertices[e.a].edges.push(i);
        vertices[e.b].edges.push(i);
        vertices[e.a].neighbors.push(e.b);
        vertices[e.b].neighbors.push(e.a);
    }

    // Ports: 9 coastal edges spread evenly around the island.
    let mid: Vec<(f64, f64)> = edges
        .iter()
        .map(|e| {
            let (a, b) = (&vertices[e.a], &vertices[e.b]);
            ((a.x + b.x) / 2.0, (a.y + b.y) / 2.0)
        })
        .collect();
    let mut coast: Vec<usize> = (0..edges.len()).filter(|&e| ecount[e] == 1).collect();
    coast.sort_by(|&a, &b| {
        let ta = mid[a].1.atan2(mid[a].0);
        let tb = mid[b].1.atan2(mid[b].0);
        ta.total_cmp(&tb)
    });
    let mut kinds: Vec<Option<Resource>> = vec![None; 4];
    kinds.extend(Resource::ALL.iter().map(|r| Some(*r)));
    kinds.shuffle(&mut rng);
    let mut ports = Vec::new();
    let n = coast.len();
    for (i, kind) in kinds.into_iter().enumerate() {
        let e = coast[i * n / 9];
        let (a, b) = (edges[e].a, edges[e].b);
        let id = ports.len();
        ports.push(Port {
            resource: kind,
            ratio: if kind.is_some() { 2 } else { 3 },
            vertices: [a, b],
            x: mid[e].0 * 1.2,
            y: mid[e].1 * 1.2,
        });
        vertices[a].port = Some(id);
        vertices[b].port = Some(id);
    }

    Board {
        hexes,
        vertices,
        edges,
        ports,
    }
}
