use std::collections::{BTreeMap, HashMap};
use std::f64::consts::PI;

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use super::Graph;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Point2D {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct NodeLayout {
    pub hierarchical: Point2D,
    pub force: Point2D,
    pub repo: Point2D,
    pub group: Point2D,
}

pub fn compute_layouts(graph: &Graph) -> Vec<NodeLayout> {
    let n = graph.node_count();
    if n == 0 {
        return Vec::new();
    }

    let ((hierarchical, force), (repos, groups)) = rayon::join(
        || rayon::join(|| compute_hierarchical(graph), || compute_force(graph)),
        || {
            rayon::join(
                || clustered(graph, |node| Some(&node.repo)),
                || clustered(graph, |node| node.groups.first().map(String::as_str)),
            )
        },
    );

    hierarchical
        .into_iter()
        .zip(force)
        .enumerate()
        .map(|(index, (h, f))| NodeLayout {
            hierarchical: sanitize_point(h),
            force: sanitize_point(f),
            repo: repos[index],
            group: groups[index],
        })
        .collect()
}

#[allow(clippy::cast_precision_loss)]
fn clustered(graph: &Graph, key: fn(&super::PackageNode) -> Option<&str>) -> Vec<Point2D> {
    let mut buckets = BTreeMap::new();
    for node in &graph.nodes {
        buckets.entry(key(node)).or_insert_with(Vec::new).push(node);
    }
    let mut disks: Vec<_> = buckets
        .into_values()
        .map(|members| {
            let mut radius = 0;
            while 1 + 3 * radius * (radius + 1) < members.len() {
                radius += 1;
            }
            (radius, members)
        })
        .collect();
    disks.sort_by_key(|(_, members)| std::cmp::Reverse(members.len()));
    let area: usize = disks
        .iter()
        .map(|(radius, _)| (radius * 2 + 6).pow(2))
        .sum();
    let height = (area * 2 / 3).isqrt().max(disks[0].0 * 2 + 6);
    let mut points = vec![Point2D { x: 0.0, y: 0.0 }; graph.node_count()];
    let mut left = 0;
    let mut remaining = disks.as_mut_slice();
    while !remaining.is_empty() {
        let mut used = 0;
        let mut count = 0;
        for (radius, _) in remaining.iter() {
            let diameter = 2 * radius + 6;
            if used + diameter > height {
                break;
            }
            used += diameter;
            count += 1;
        }
        let (column, rest) = remaining.split_at_mut(count);
        remaining = rest;
        let width = (column[0].0 * 2 + 6).max(10);
        let center_x = left as f64 + width as f64 / 2.0;
        let mut top = (height - used) as f64 / 2.0;
        for (radius, members) in column {
            let center_y = -(top + *radius as f64 + 3.0);
            top += (*radius * 2 + 6) as f64;
            members.sort_by_key(|node| (std::cmp::Reverse(node.level), node.scc_id));
            let mut start = 0;
            for ring in 0..=*radius {
                let end = (start + (ring * 6).max(1)).min(members.len());
                for (position, node) in members[start..end].iter().enumerate() {
                    let angle =
                        2.0 * PI * position as f64 / (end - start) as f64 + ring as f64 * 2.4;
                    let (sin_a, cos_a) = angle.sin_cos();
                    points[node.id.index()] = Point2D {
                        x: center_x + ring as f64 * cos_a,
                        y: center_y + ring as f64 * sin_a,
                    };
                }
                start = end;
            }
        }
        left += width;
    }
    normalize_coords(&mut points, 960.0);
    points
}

#[inline]
fn sanitize_point(point: Point2D) -> Point2D {
    Point2D {
        x: if point.x.is_finite() { point.x } else { 0.0 },
        y: if point.y.is_finite() { point.y } else { 0.0 },
    }
}

#[allow(clippy::cast_precision_loss)]
fn compute_hierarchical(graph: &Graph) -> Vec<Point2D> {
    const X_STEP: f64 = 52.0;
    const SUB_ROW_Y_STEP: f64 = 70.0;
    const LAYER_GAP_Y: f64 = 120.0;
    const MAX_PER_ROW: usize = 60;

    let n = graph.node_count();
    if n == 1 {
        return vec![Point2D { x: 0.0, y: 0.0 }];
    }

    // Precompute compact integer tie-break ranks matching `(repo, scc_id, name)` once.
    // `graph.nodes` is already sorted by `name`, so index order equals name order.
    let mut order_all: Vec<usize> = (0..n).collect();
    order_all.sort_unstable_by(|&a, &b| {
        let na = &graph.nodes[a];
        let nb = &graph.nodes[b];
        na.repo
            .cmp(&nb.repo)
            .then_with(|| na.scc_id.cmp(&nb.scc_id))
            .then_with(|| a.cmp(&b))
    });
    let mut tie_rank = vec![0u32; n];
    for (rank, &idx) in order_all.iter().enumerate() {
        tie_rank[idx] = u32::try_from(rank).unwrap_or(u32::MAX);
    }

    let levels: Vec<u32> = graph.nodes.iter().map(|node| node.level).collect();
    let max_level = levels.iter().copied().max().unwrap_or(0) as usize;
    let mut layers: Vec<Vec<usize>> = vec![Vec::new(); max_level + 1];
    // Inserting in `order_all` order gives each layer its exact initial `(repo, scc_id, name)` order.
    for &idx in &order_all {
        layers[levels[idx] as usize].push(idx);
    }

    // 4 sweeps of barycenter ordering (2 bottom-up + 2 top-down) to reduce edge crossings.
    let mut rank_in_layer = vec![0.0f64; n];
    let mut scored = Vec::with_capacity(n);
    for sweep in 0..4 {
        update_layer_ranks(&layers, &mut rank_in_layer);
        if sweep % 2 == 0 {
            for layer in layers.iter_mut().skip(1) {
                sort_layer_by_barycenter(
                    graph,
                    &levels,
                    &tie_rank,
                    layer,
                    &rank_in_layer,
                    true,
                    &mut scored,
                );
                update_single_layer_ranks(layer, &mut rank_in_layer);
            }
        } else {
            for layer in layers.iter_mut().rev().skip(1) {
                sort_layer_by_barycenter(
                    graph,
                    &levels,
                    &tie_rank,
                    layer,
                    &rank_in_layer,
                    false,
                    &mut scored,
                );
                update_single_layer_ranks(layer, &mut rank_in_layer);
            }
        }
    }

    // Assign coordinates; wrap wide layers into compact sub-rows for readable aspect ratio.
    let mut coords = vec![Point2D { x: 0.0, y: 0.0 }; n];
    let mut current_y = 0.0f64;

    for layer in &layers {
        if layer.is_empty() {
            continue;
        }
        let rows = layer.len().div_ceil(MAX_PER_ROW);
        let cols_per_row = layer.len().div_ceil(rows);

        for (pos, &node_idx) in layer.iter().enumerate() {
            let row = pos / cols_per_row;
            let col = pos % cols_per_row;
            let row_len = if row + 1 == rows {
                layer.len() - row * cols_per_row
            } else {
                cols_per_row
            };
            let row_width = (row_len.saturating_sub(1) as f64) * X_STEP;
            let x = (col as f64) * X_STEP - row_width * 0.5;
            let y = current_y + (row as f64) * SUB_ROW_Y_STEP;
            coords[node_idx] = Point2D { x, y };
        }

        current_y += ((rows.saturating_sub(1) as f64) * SUB_ROW_Y_STEP) + LAYER_GAP_Y;
    }

    normalize_coords_rect(&mut coords, 1000.0, 580.0);
    coords
}

#[allow(clippy::cast_precision_loss)]
fn update_layer_ranks(layers: &[Vec<usize>], ranks: &mut [f64]) {
    for layer in layers {
        update_single_layer_ranks(layer, ranks);
    }
}

#[allow(clippy::cast_precision_loss)]
fn update_single_layer_ranks(layer: &[usize], ranks: &mut [f64]) {
    let denom = layer.len().max(1) as f64;
    let inv_denom = 1.0 / denom;
    for (pos, &node_idx) in layer.iter().enumerate() {
        ranks[node_idx] = (pos as f64 + 0.5) * inv_denom;
    }
}

#[allow(clippy::cast_precision_loss)]
fn sort_layer_by_barycenter(
    graph: &Graph,
    levels: &[u32],
    tie_rank: &[u32],
    layer: &mut [usize],
    ranks: &[f64],
    use_deps: bool,
    scored: &mut Vec<(usize, f64, u32)>,
) {
    if layer.len() <= 1 {
        return;
    }
    scored.clear();
    for &idx in layer.iter() {
        let neighbors = if use_deps {
            graph.hard_deps_slice(idx)
        } else {
            graph.hard_rev_slice(idx)
        };
        let own_level = levels[idx];
        let mut sum = 0.0f64;
        let mut count = 0u32;
        for &nbr in neighbors {
            let ni = nbr.index();
            if levels[ni] != own_level {
                sum += ranks[ni];
                count += 1;
            }
        }
        let barycenter = if count > 0 {
            sum / f64::from(count)
        } else {
            ranks[idx]
        };
        scored.push((idx, barycenter, tie_rank[idx]));
    }

    scored
        .sort_unstable_by(|&(_, ba, ra), &(_, bb, rb)| ba.total_cmp(&bb).then_with(|| ra.cmp(&rb)));

    for (slot, &(idx, _, _)) in layer.iter_mut().zip(scored.iter()) {
        *slot = idx;
    }
}

#[derive(Clone, Copy)]
struct PosF32 {
    x: f32,
    y: f32,
}

#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
fn build_undirected_adj_csr(graph: &Graph, attr_scale: f32) -> (Vec<u32>, Vec<(u32, f32)>) {
    let n = graph.node_count();
    let mut adj_offsets = Vec::with_capacity(n + 1);
    let mut adj_edges: Vec<(u32, f32)> = Vec::with_capacity(graph.hard_deps_data.len() * 2);
    let mut scratch_nbrs = Vec::with_capacity(32);
    adj_offsets.push(0u32);
    for idx in 0..n {
        scratch_nbrs.clear();
        for &dep in graph.hard_deps_slice(idx) {
            scratch_nbrs.push(dep.0);
        }
        for &rev in graph.hard_rev_slice(idx) {
            scratch_nbrs.push(rev.0);
        }
        scratch_nbrs.sort_unstable();
        scratch_nbrs.dedup();
        let deg_u = (scratch_nbrs.len().max(1)) as f64;
        for &v in &scratch_nbrs {
            let vi = v as usize;
            let deg_v =
                (graph.hard_deps_slice(vi).len() + graph.hard_rev_slice(vi).len()).max(1) as f64;
            let weight = (1.0 / (deg_u * deg_v).powf(0.22)) as f32 * attr_scale;
            adj_edges.push((v, weight));
        }
        adj_offsets.push(u32::try_from(adj_edges.len()).unwrap_or(u32::MAX));
    }
    (adj_offsets, adj_edges)
}

struct ForceStepCtx<'a> {
    pos: &'a [PosF32],
    flat_cells: &'a [FlatCell],
    adj_offsets: &'a [u32],
    adj_edges: &'a [(u32, f32)],
    k_sq: f32,
    temp: f32,
    max_group_radius: f32,
}

impl ForceStepCtx<'_> {
    #[inline]
    fn apply_spring_and_step(&self, i: usize, p: PosF32, mut fx: f32, mut fy: f32) -> PosF32 {
        let e_start = self.adj_offsets[i] as usize;
        let e_end = self.adj_offsets[i + 1] as usize;
        for &(j, pre_weight) in &self.adj_edges[e_start..e_end] {
            let pj = self.pos[j as usize];
            let dx = pj.x - p.x;
            let dy = pj.y - p.y;
            let factor = (dx * dx + dy * dy + 1e-4).sqrt() * pre_weight;
            fx += dx * factor;
            fy += dy * factor;
        }

        fx -= p.x * 0.04;
        fy -= p.y * 0.04;

        let disp_sq = fx * fx + fy * fy;
        if disp_sq > 1e-18 {
            let disp_len = disp_sq.sqrt();
            let scale = disp_len.min(self.temp) / disp_len;
            PosF32 {
                x: p.x + fx * scale,
                y: p.y + fy * scale,
            }
        } else {
            p
        }
    }

    fn step_group8(&self, grp: &[(u32, u32)], out: &mut [PosF32]) {
        let mut px = [0.0f32; 8];
        let mut py = [0.0f32; 8];
        let mut ids = [0usize; 8];
        let mut g_min_x = f32::INFINITY;
        let mut g_max_x = f32::NEG_INFINITY;
        let mut g_min_y = f32::INFINITY;
        let mut g_max_y = f32::NEG_INFINITY;

        for lane in 0..8 {
            let id = grp[lane].1 as usize;
            ids[lane] = id;
            let p = self.pos[id];
            px[lane] = p.x;
            py[lane] = p.y;
            g_min_x = g_min_x.min(p.x);
            g_max_x = g_max_x.max(p.x);
            g_min_y = g_min_y.min(p.y);
            g_max_y = g_max_y.max(p.y);
        }

        let gcx = f32::midpoint(g_min_x, g_max_x);
        let gcy = f32::midpoint(g_min_y, g_max_y);
        let gr = ((g_max_x - g_min_x).hypot(g_max_y - g_min_y)) * 0.5;

        let (fx, fy) = if gr <= self.max_group_radius {
            repulsive_force_group8(self.flat_cells, &px, &py, gcx, gcy, gr, self.k_sq)
        } else {
            let mut sfx = [0.0f32; 8];
            let mut sfy = [0.0f32; 8];
            for lane in 0..8 {
                let p = PosF32 {
                    x: px[lane],
                    y: py[lane],
                };
                let (rx, ry) = repulsive_force_flat(self.flat_cells, p, self.k_sq);
                sfx[lane] = rx;
                sfy[lane] = ry;
            }
            (sfx, sfy)
        };

        for lane in 0..8 {
            let p = PosF32 {
                x: px[lane],
                y: py[lane],
            };
            out[lane] = self.apply_spring_and_step(ids[lane], p, fx[lane], fy[lane]);
        }
    }
}

#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
fn compute_force(graph: &Graph) -> Vec<Point2D> {
    let n = graph.node_count();
    if n == 1 {
        return vec![Point2D { x: 0.0, y: 0.0 }];
    }

    let initial = initial_repo_spiral_positions(graph);
    let mut pos: Vec<PosF32> = initial
        .iter()
        .map(|p| PosF32 {
            x: p.x as f32,
            y: p.y as f32,
        })
        .collect();
    let mut next_pos = vec![PosF32 { x: 0.0, y: 0.0 }; n];

    let iterations = if n > 2500 { 40 } else { 55 };
    let area = (n as f64) * 900.0;
    let k = (area / (n as f64)).sqrt() as f32;
    let k_sq = k * k;
    let initial_temp = (area.sqrt()) * 0.14;
    let theta: f32 = 0.95;
    let inv_theta_sq: f32 = 1.0 / (theta * theta);

    let (adj_offsets, adj_edges) = build_undirected_adj_csr(graph, 0.18 / k);
    let mut tree_builder = FlatQuadTreeBuilder::with_capacity(n);
    let mut morton_order: Vec<(u32, u32)> = vec![(0, 0); n];
    let mut group_out: Vec<PosF32> = vec![PosF32 { x: 0.0, y: 0.0 }; n];
    let chunk_groups = (n.div_ceil(8) / (rayon::current_num_threads().max(1) * 2)).clamp(4, 32);

    for iter in 0..iterations {
        let progress = f64::from(iter) / f64::from(iterations);
        let temp = (initial_temp * (1.0 - progress).powf(1.4).max(0.02)) as f32;
        let (flat_cells, min_x, min_y, inv_span, span) = tree_builder.build(&pos, inv_theta_sq);

        for (idx, p) in pos.iter().enumerate() {
            let qx = (((p.x - min_x) * inv_span).clamp(0.0, 1.0) * 65535.0) as u32;
            let qy = (((p.y - min_y) * inv_span).clamp(0.0, 1.0) * 65535.0) as u32;
            morton_order[idx] = (morton_2d(qx, qy), u32::try_from(idx).unwrap_or(u32::MAX));
        }
        morton_order.sort_unstable();

        let ctx = ForceStepCtx {
            pos: &pos,
            flat_cells,
            adj_offsets: &adj_offsets,
            adj_edges: &adj_edges,
            k_sq,
            temp,
            max_group_radius: span * 0.10,
        };

        group_out
            .par_chunks_mut(chunk_groups * 8)
            .enumerate()
            .for_each(|(chunk_idx, out_slice)| {
                let start = chunk_idx * chunk_groups * 8;
                let mut offset = 0usize;
                let total = out_slice.len();
                while offset + 8 <= total {
                    ctx.step_group8(
                        &morton_order[start + offset..start + offset + 8],
                        &mut out_slice[offset..offset + 8],
                    );
                    offset += 8;
                }
                while offset < total {
                    let i = morton_order[start + offset].1 as usize;
                    let p = ctx.pos[i];
                    let (fx, fy) = repulsive_force_flat(ctx.flat_cells, p, ctx.k_sq);
                    out_slice[offset] = ctx.apply_spring_and_step(i, p, fx, fy);
                    offset += 1;
                }
            });

        for (slot_idx, &(_, orig_id)) in morton_order.iter().enumerate() {
            next_pos[orig_id as usize] = group_out[slot_idx];
        }

        std::mem::swap(&mut pos, &mut next_pos);
    }

    let mut coords: Vec<Point2D> = pos
        .into_iter()
        .map(|p| Point2D {
            x: f64::from(p.x),
            y: f64::from(p.y),
        })
        .collect();
    normalize_coords(&mut coords, 1000.0);
    spread_force_nodes(graph, &mut coords);
    coords
}

#[derive(Clone, Copy)]
struct SpreadNode {
    x: f64,
    y: f64,
    radius: f64,
    id: u32,
}

#[allow(clippy::cast_precision_loss)]
fn spread_force_nodes(graph: &Graph, points: &mut [Point2D]) {
    let spacing = 1180.0 / (points.len() as f64).sqrt();
    let mut nodes: Vec<SpreadNode> = points
        .iter()
        .zip(&graph.nodes)
        .enumerate()
        .map(|(idx, (point, node))| {
            let radius = point.x.hypot(point.y) / 1000.0;
            let scale = 1.9 / (0.9 + radius);
            let weight = (node.size as f64 / 536_870_912.0).min(1.0);
            SpreadNode {
                x: point.x * scale,
                y: point.y * scale,
                radius: spacing * (0.5 + 0.45 * weight.sqrt()),
                id: u32::try_from(idx).unwrap_or(u32::MAX),
            }
        })
        .collect();

    let n = nodes.len();
    for _ in 0..12 {
        nodes.sort_unstable_by(|a, b| a.x.total_cmp(&b.x).then_with(|| a.id.cmp(&b.id)));
        for first in 0..n {
            let (left, right) = nodes.split_at_mut(first + 1);
            let first_node = &mut left[first];
            let mut fx = first_node.x;
            let mut fy = first_node.y;
            let fr = first_node.radius;
            let limit = fr + spacing;
            for other in right {
                let delta_x = other.x - fx;
                if delta_x >= limit {
                    break;
                }
                let delta_y = other.y - fy;
                let minimum = fr + other.radius;
                let distance_sq = delta_x * delta_x + delta_y * delta_y;
                if distance_sq >= minimum * minimum {
                    continue;
                }
                let (push_x, push_y) = if distance_sq > 0.0 {
                    let distance = distance_sq.sqrt();
                    let factor = (minimum - distance) * 0.5 / distance;
                    (delta_x * factor, delta_y * factor)
                } else {
                    (minimum * 0.5, 0.0)
                };
                fx -= push_x;
                fy -= push_y;
                other.x += push_x;
                other.y += push_y;
            }
            first_node.x = fx;
            first_node.y = fy;
        }
    }

    for node in nodes {
        points[node.id as usize] = Point2D {
            x: node.x,
            y: node.y,
        };
    }
}

#[allow(clippy::cast_precision_loss)]
fn initial_repo_spiral_positions(graph: &Graph) -> Vec<Point2D> {
    let n = graph.node_count();
    let mut repo_order: Vec<&str> = graph.nodes.iter().map(|node| node.repo.as_str()).collect();
    repo_order.sort_unstable();
    repo_order.dedup();

    let repo_centers: HashMap<&str, Point2D> = repo_order
        .iter()
        .enumerate()
        .map(|(idx, &repo)| {
            let count = repo_order.len().max(1) as f64;
            let angle = (idx as f64) * (2.0 * PI / count);
            let radius = if repo_order.len() <= 1 { 0.0 } else { 220.0 };
            let (sin_a, cos_a) = angle.sin_cos();
            (
                repo,
                Point2D {
                    x: radius * cos_a,
                    y: radius * sin_a,
                },
            )
        })
        .collect();

    let mut per_repo_idx: HashMap<&str, usize> = HashMap::new();
    let golden_angle = PI * (3.0 - 5.0f64.sqrt());
    let mut coords = vec![Point2D { x: 0.0, y: 0.0 }; n];

    for (idx, node) in graph.nodes.iter().enumerate() {
        let local_seq = per_repo_idx.entry(node.repo.as_str()).or_insert(0);
        let k = *local_seq;
        *local_seq += 1;

        let center = repo_centers
            .get(node.repo.as_str())
            .copied()
            .unwrap_or(Point2D { x: 0.0, y: 0.0 });
        let r = 14.0 * ((k + 1) as f64).sqrt();
        let angle = (k as f64) * golden_angle;
        let (sin_a, cos_a) = angle.sin_cos();
        coords[idx] = Point2D {
            x: center.x + r * cos_a,
            y: center.y + r * sin_a,
        };
    }

    coords
}

#[allow(clippy::cast_precision_loss)]
fn normalize_coords(coords: &mut [Point2D], target_half_span: f64) {
    if coords.is_empty() {
        return;
    }

    let mut sum_x = 0.0f64;
    let mut sum_y = 0.0f64;
    for p in coords.iter() {
        if p.x.is_finite() {
            sum_x += p.x;
        }
        if p.y.is_finite() {
            sum_y += p.y;
        }
    }
    let inv_n = 1.0 / (coords.len() as f64);
    let mean_x = sum_x * inv_n;
    let mean_y = sum_y * inv_n;

    let mut max_abs = 0.0f64;
    for p in coords.iter_mut() {
        p.x = if p.x.is_finite() { p.x - mean_x } else { 0.0 };
        p.y = if p.y.is_finite() { p.y - mean_y } else { 0.0 };
        max_abs = max_abs.max(p.x.abs()).max(p.y.abs());
    }

    if max_abs > 1e-6 {
        let scale = target_half_span / max_abs;
        for p in coords.iter_mut() {
            p.x *= scale;
            p.y *= scale;
        }
    }
}

#[allow(clippy::cast_precision_loss)]
fn normalize_coords_rect(coords: &mut [Point2D], half_width: f64, half_height: f64) {
    if coords.is_empty() {
        return;
    }

    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for p in coords.iter() {
        if p.x.is_finite() {
            min_x = min_x.min(p.x);
            max_x = max_x.max(p.x);
        }
        if p.y.is_finite() {
            min_y = min_y.min(p.y);
            max_y = max_y.max(p.y);
        }
    }

    let center_x = if min_x.is_finite() && max_x.is_finite() {
        f64::midpoint(min_x, max_x)
    } else {
        0.0
    };
    let center_y = if min_y.is_finite() && max_y.is_finite() {
        f64::midpoint(min_y, max_y)
    } else {
        0.0
    };
    let span_x = (max_x - min_x) * 0.5;
    let span_y = (max_y - min_y) * 0.5;
    let scale_x = if span_x > 1e-6 {
        half_width / span_x
    } else {
        1.0
    };
    let scale_y = if span_y > 1e-6 {
        half_height / span_y
    } else {
        1.0
    };

    for p in coords.iter_mut() {
        p.x = if p.x.is_finite() {
            (p.x - center_x) * scale_x
        } else {
            0.0
        };
        p.y = if p.y.is_finite() {
            (p.y - center_y) * scale_y
        } else {
            0.0
        };
    }
}

const MAX_QUAD_DEPTH: usize = 24;

struct BuildCell {
    cx: f32,
    cy: f32,
    half_size: f32,
    mass: f32,
    com_x: f32,
    com_y: f32,
    children: [u32; 4],
    is_leaf: bool,
}

impl BuildCell {
    #[inline]
    fn new_leaf(cx: f32, cy: f32, half_size: f32) -> Self {
        Self {
            cx,
            cy,
            half_size,
            mass: 0.0,
            com_x: 0.0,
            com_y: 0.0,
            children: [0; 4],
            is_leaf: true,
        }
    }
}

/// Compact 28-byte DFS-ordered Barnes-Hut cell enabling stackless linear traversal.
#[derive(Clone, Copy)]
struct FlatCell {
    com_x: f32,
    com_y: f32,
    mass: f32,
    thresh: f32,
    thresh_sq: f32,
    next_skip: u32,
    is_leaf: u32,
}

struct FlatQuadTreeBuilder {
    raw: Vec<BuildCell>,
    flat: Vec<FlatCell>,
}

impl FlatQuadTreeBuilder {
    fn with_capacity(n: usize) -> Self {
        Self {
            raw: Vec::with_capacity(n.saturating_mul(5).max(32)),
            flat: Vec::with_capacity(n.saturating_mul(2).max(16)),
        }
    }

    fn build(&mut self, points: &[PosF32], inv_theta_sq: f32) -> (&[FlatCell], f32, f32, f32, f32) {
        self.raw.clear();
        self.flat.clear();

        let mut min_x = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_y = f32::NEG_INFINITY;

        for p in points {
            min_x = min_x.min(p.x);
            max_x = max_x.max(p.x);
            min_y = min_y.min(p.y);
            max_y = max_y.max(p.y);
        }

        let cx = if min_x.is_finite() && max_x.is_finite() {
            f32::midpoint(min_x, max_x)
        } else {
            0.0
        };
        let cy = if min_y.is_finite() && max_y.is_finite() {
            f32::midpoint(min_y, max_y)
        } else {
            0.0
        };
        let span = (max_x - min_x).max(max_y - min_y).max(1.0);
        let half_size = span * 0.5 + 1.0;

        self.raw.push(BuildCell::new_leaf(cx, cy, half_size));

        for &p in points {
            self.insert(p);
        }

        let inv_theta = inv_theta_sq.sqrt();
        if self.raw[0].mass > 0.0 {
            self.flatten_dfs(0, inv_theta, inv_theta_sq);
        }
        (
            &self.flat,
            if min_x.is_finite() { min_x } else { 0.0 },
            if min_y.is_finite() { min_y } else { 0.0 },
            1.0 / span,
            span,
        )
    }

    fn insert(&mut self, p: PosF32) {
        let mut cell_idx = 0usize;
        let mut depth = 0usize;

        loop {
            if self.raw[cell_idx].is_leaf {
                let mass = self.raw[cell_idx].mass;
                if mass == 0.0 || depth >= MAX_QUAD_DEPTH {
                    self.raw[cell_idx].mass = mass + 1.0;
                    self.raw[cell_idx].com_x += p.x;
                    self.raw[cell_idx].com_y += p.y;
                    return;
                }

                let inv_m = 1.0 / mass;
                let existing = PosF32 {
                    x: self.raw[cell_idx].com_x * inv_m,
                    y: self.raw[cell_idx].com_y * inv_m,
                };
                if (existing.x - p.x).abs() < 1e-6 && (existing.y - p.y).abs() < 1e-6 {
                    self.raw[cell_idx].mass = mass + 1.0;
                    self.raw[cell_idx].com_x += p.x;
                    self.raw[cell_idx].com_y += p.y;
                    return;
                }

                self.subdivide(cell_idx);
                let q_existing = quadrant(&self.raw[cell_idx], existing);
                let child_existing = self.raw[cell_idx].children[q_existing] as usize;
                self.raw[child_existing].mass = mass;
                self.raw[child_existing].com_x = existing.x * mass;
                self.raw[child_existing].com_y = existing.y * mass;
            }

            self.raw[cell_idx].mass += 1.0;
            self.raw[cell_idx].com_x += p.x;
            self.raw[cell_idx].com_y += p.y;

            let q = quadrant(&self.raw[cell_idx], p);
            cell_idx = self.raw[cell_idx].children[q] as usize;
            depth += 1;
        }
    }

    fn subdivide(&mut self, cell_idx: usize) {
        let cx = self.raw[cell_idx].cx;
        let cy = self.raw[cell_idx].cy;
        let child_half = self.raw[cell_idx].half_size * 0.5;
        let base_id = u32::try_from(self.raw.len()).unwrap_or(u32::MAX);

        self.raw.push(BuildCell::new_leaf(
            cx - child_half,
            cy - child_half,
            child_half,
        ));
        self.raw.push(BuildCell::new_leaf(
            cx + child_half,
            cy - child_half,
            child_half,
        ));
        self.raw.push(BuildCell::new_leaf(
            cx - child_half,
            cy + child_half,
            child_half,
        ));
        self.raw.push(BuildCell::new_leaf(
            cx + child_half,
            cy + child_half,
            child_half,
        ));

        self.raw[cell_idx].children = [base_id, base_id + 1, base_id + 2, base_id + 3];
        self.raw[cell_idx].is_leaf = false;
    }

    fn flatten_dfs(&mut self, raw_idx: usize, inv_theta: f32, inv_theta_sq: f32) {
        let cell = &self.raw[raw_idx];
        let inv_m = 1.0 / cell.mass;
        let width = cell.half_size * 2.0;
        let is_leaf = cell.is_leaf;
        let children = cell.children;
        let flat_idx = self.flat.len();

        self.flat.push(FlatCell {
            com_x: cell.com_x * inv_m,
            com_y: cell.com_y * inv_m,
            mass: cell.mass,
            thresh: width * inv_theta,
            thresh_sq: width * width * inv_theta_sq,
            next_skip: u32::try_from(flat_idx + 1).unwrap_or(u32::MAX),
            is_leaf: u32::from(is_leaf),
        });

        if !is_leaf {
            for child in children {
                if self.raw[child as usize].mass > 0.0 {
                    self.flatten_dfs(child as usize, inv_theta, inv_theta_sq);
                }
            }
            self.flat[flat_idx].next_skip = u32::try_from(self.flat.len()).unwrap_or(u32::MAX);
        }
    }
}

#[inline]
fn morton_2d(x: u32, y: u32) -> u32 {
    fn spread(mut v: u32) -> u32 {
        v &= 0x0000_ffff;
        v = (v | (v << 8)) & 0x00ff_00ff;
        v = (v | (v << 4)) & 0x0f0f_0f0f;
        v = (v | (v << 2)) & 0x3333_3333;
        (v | (v << 1)) & 0x5555_5555
    }
    spread(x) | (spread(y) << 1)
}

/// Evaluates Barnes-Hut repulsion for 8 spatially adjacent nodes in a single tree walk.
/// The fixed 8-lane branchless inner loop auto-vectorizes cleanly to hardware SIMD `sqrtps`/`divps`.
#[inline]
fn repulsive_force_group8(
    cells: &[FlatCell],
    px: &[f32; 8],
    py: &[f32; 8],
    gcx: f32,
    gcy: f32,
    gr: f32,
    k_sq: f32,
) -> ([f32; 8], [f32; 8]) {
    let mut fx = [0.0f32; 8];
    let mut fy = [0.0f32; 8];
    let mut idx = 0usize;
    let len = cells.len();

    while idx < len {
        let cell = &cells[idx];
        let is_leaf = cell.is_leaf != 0;
        let far_enough = if is_leaf {
            true
        } else {
            let gdx = gcx - cell.com_x;
            let gdy = gcy - cell.com_y;
            let gdist_sq = gdx * gdx + gdy * gdy;
            let min_r = cell.thresh + gr;
            gdist_sq > min_r * min_r
        };

        if far_enough {
            let km = k_sq * cell.mass;
            let cx = cell.com_x;
            let cy = cell.com_y;
            for lane in 0..8 {
                let dx = px[lane] - cx;
                let dy = py[lane] - cy;
                let soft_sq = dx * dx + dy * dy + 4.0;
                let factor = km / (soft_sq * soft_sq.sqrt());
                fx[lane] += dx * factor;
                fy[lane] += dy * factor;
            }
            idx = cell.next_skip as usize;
        } else {
            idx += 1;
        }
    }

    (fx, fy)
}

#[inline]
fn repulsive_force_flat(cells: &[FlatCell], p: PosF32, k_sq: f32) -> (f32, f32) {
    let mut fx = 0.0f32;
    let mut fy = 0.0f32;
    let mut idx = 0usize;
    let len = cells.len();

    while idx < len {
        let cell = &cells[idx];
        let dx = p.x - cell.com_x;
        let dy = p.y - cell.com_y;
        let dist_sq = dx * dx + dy * dy;

        if cell.is_leaf != 0 {
            if dist_sq > 1e-6 {
                let soft_sq = dist_sq + 4.0;
                let factor = (k_sq * cell.mass) / (soft_sq * soft_sq.sqrt());
                fx += dx * factor;
                fy += dy * factor;
            }
            idx += 1;
        } else if cell.thresh_sq < dist_sq + 1.0 {
            let soft_sq = dist_sq + 4.0;
            let factor = (k_sq * cell.mass) / (soft_sq * soft_sq.sqrt());
            fx += dx * factor;
            fy += dy * factor;
            idx = cell.next_skip as usize;
        } else {
            idx += 1;
        }
    }

    (fx, fy)
}

#[inline]
fn quadrant(cell: &BuildCell, p: PosF32) -> usize {
    let east = usize::from(p.x >= cell.cx);
    let north = usize::from(p.y >= cell.cy);
    (north << 1) | east
}
