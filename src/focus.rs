// Focus mode: tile the chosen cards over the whole stage.
// The steps: pick a grid, pack the cards, let neighbours absorb holes, cut the grid
// into a split tree, then lay the tree out with a fixed gap.
use egui::{pos2, vec2, Rect};

pub const FOCUS_GAP: f32 = 20.0;
pub const FOCUS_MARGIN: f32 = 14.0;
pub const FOCUS_BAND: f32 = 44.0;
pub const VIEW_SCALE: f32 = 0.72;
pub const TILE_ASPECT: f32 = 1.15;
pub const MAX_COLS: usize = 8;
pub const MAX_ROWS: usize = 6;
const MIN_CELL: f32 = 60.0;
const BOX_MIN: f32 = 160.0;

/// The card's own shape, held to 0.55..2.4 (1.15 when it has none).
pub fn wanted_aspect(w: f32, h: f32) -> f32 {
    if w <= 0.0 || h <= 0.0 { TILE_ASPECT } else { (w / h).clamp(0.55, 2.4) }
}

#[derive(Clone, Copy, Debug)]
struct Span {
    w: usize,
    h: usize,
}

#[derive(Clone, Copy, Debug)]
struct Placed {
    c: usize,
    r: usize,
    w: usize,
    h: usize,
    want: usize,
    clipped: bool,
}

struct Grid {
    tiles: Vec<Placed>,
    rows: usize,
    holes: usize,
    absorbed: usize,
    clipped: usize,
    score: f32,
}

/// One card 2.5 times the median size (or more) of three or more takes a 2x2 tile.
fn intent_spans(sizes: &[(f32, f32)]) -> Vec<Span> {
    let mut spans = vec![Span { w: 1, h: 1 }; sizes.len()];
    if sizes.len() >= 3 {
        let areas: Vec<f32> = sizes.iter().map(|(w, h)| w * h).collect();
        let mut sorted = areas.clone();
        sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let median = sorted[sorted.len() / 2];
        if median > 0.0 {
            let big: Vec<usize> = (0..areas.len()).filter(|&i| areas[i] >= median * 2.5).collect();
            if big.len() == 1 {
                spans[big[0]] = Span { w: 2, h: 2 };
            }
        }
    }
    spans
        .into_iter()
        .map(|s| Span { w: s.w.clamp(1, MAX_COLS), h: s.h.clamp(1, MAX_ROWS) })
        .collect()
}

/// First free place for each tile, row by row.
fn pack(spans: &[Span], cols: usize) -> (Vec<Placed>, Vec<Vec<i32>>) {
    let mut cells: Vec<Vec<i32>> = vec![];
    let mut out = vec![];
    for (idx, s) in spans.iter().enumerate() {
        let w = s.w.min(cols);
        let h = s.h;
        let mut row = 0;
        'search: loop {
            while cells.len() < row + h {
                cells.push(vec![-1; cols]);
            }
            for c in 0..=(cols - w) {
                let free = (row..row + h).all(|r| (c..c + w).all(|cc| cells[r][cc] == -1));
                if free {
                    for r in row..row + h {
                        for cc in c..c + w {
                            cells[r][cc] = idx as i32;
                        }
                    }
                    out.push(Placed { c, r: row, w, h, want: s.w * s.h, clipped: w != s.w });
                    break 'search;
                }
            }
            row += 1;
        }
    }
    (out, cells)
}

/// Each empty cell is taken by the smallest neighbouring tile that can grow into it whole
/// (left, right, above, below; the first wins a tie), until nothing changes.
fn fill_gaps(mut tiles: Vec<Placed>, mut cells: Vec<Vec<i32>>, cols: usize) -> Grid {
    let at = |cells: &Vec<Vec<i32>>, r: i64, c: i64| -> i32 {
        if r < 0 || c < 0 || r as usize >= cells.len() || c as usize >= cols { -1 } else { cells[r as usize][c as usize] }
    };
    let passes = cols * cells.len() + 4;
    for _ in 0..passes {
        let mut changed = 0;
        for r in 0..cells.len() {
            for c in 0..cols {
                if cells[r][c] != -1 {
                    continue;
                }
                let (ri, ci) = (r as i64, c as i64);
                let col_free = |cells: &Vec<Vec<i32>>, col: usize, r0: usize, n: usize| (r0..r0 + n).all(|rr| at(cells, rr as i64, col as i64) == -1);
                let row_free = |cells: &Vec<Vec<i32>>, row: usize, c0: usize, n: usize| (c0..c0 + n).all(|cc| at(cells, row as i64, cc as i64) == -1);
                let mut best: Option<(usize, Placed)> = None;
                let mut best_area = usize::MAX;
                let mut consider = |k: usize, grown: Placed, tiles: &Vec<Placed>| {
                    let area = tiles[k].w * tiles[k].h;
                    if area < best_area {
                        best_area = area;
                        best = Some((k, grown));
                    }
                };
                let left = at(&cells, ri, ci - 1);
                if left >= 0 {
                    let t = tiles[left as usize];
                    if t.c + t.w == c && col_free(&cells, c, t.r, t.h) {
                        consider(left as usize, Placed { w: t.w + 1, ..t }, &tiles);
                    }
                }
                let right = at(&cells, ri, ci + 1);
                if right >= 0 {
                    let t = tiles[right as usize];
                    if t.c == c + 1 && col_free(&cells, c, t.r, t.h) {
                        consider(right as usize, Placed { c, w: t.w + 1, ..t }, &tiles);
                    }
                }
                let up = at(&cells, ri - 1, ci);
                if up >= 0 {
                    let t = tiles[up as usize];
                    if t.r + t.h == r && row_free(&cells, r, t.c, t.w) {
                        consider(up as usize, Placed { h: t.h + 1, ..t }, &tiles);
                    }
                }
                let down = at(&cells, ri + 1, ci);
                if down >= 0 {
                    let t = tiles[down as usize];
                    if t.r == r + 1 && row_free(&cells, r, t.c, t.w) {
                        consider(down as usize, Placed { r, h: t.h + 1, ..t }, &tiles);
                    }
                }
                if let Some((k, g)) = best {
                    tiles[k] = g;
                    for rr in g.r..g.r + g.h {
                        for cc in g.c..g.c + g.w {
                            cells[rr][cc] = k as i32;
                        }
                    }
                    changed += 1;
                }
            }
        }
        if changed == 0 {
            break;
        }
    }
    while cells.len() > 1 && cells.last().map(|row| row.iter().all(|&x| x == -1)).unwrap_or(false) {
        cells.pop();
    }
    let holes = cells.iter().flatten().filter(|&&x| x == -1).count();
    let absorbed = tiles.iter().map(|t| (t.w * t.h).saturating_sub(t.want)).sum();
    let clipped = tiles.iter().filter(|t| t.clipped).count();
    Grid { tiles, rows: cells.len().max(1), holes, absorbed, clipped, score: f32::INFINITY }
}

/// The best column count for these spans in a w by h box.
fn grid_for(spans: &[Span], aspects: &[f32], w: f32, h: f32) -> Option<(Grid, usize)> {
    let area: usize = spans.iter().map(|s| s.w * s.h).sum();
    let widest = spans.iter().map(|s| s.w).max().unwrap_or(1);
    let max_cols = area.max(widest).clamp(1, MAX_COLS);
    let mut best: Option<(Grid, usize)> = None;
    let mut first: Option<(Grid, usize)> = None;
    for cols in 1..=max_cols {
        let (placed, cells) = pack(spans, cols);
        let mut g = fill_gaps(placed, cells, cols);
        let cw = (w - (cols as f32 - 1.0) * FOCUS_GAP) / cols as f32;
        let ch = (h - (g.rows as f32 - 1.0) * FOCUS_GAP) / g.rows as f32;
        if cw < MIN_CELL || ch < MIN_CELL {
            if first.is_none() {
                first = Some((g, cols));
            }
            continue;
        }
        let mut p = 0.0;
        for (i, t) in g.tiles.iter().enumerate() {
            let tw = t.w as f32 * cw + (t.w as f32 - 1.0) * FOCUS_GAP;
            let th = t.h as f32 * ch + (t.h as f32 - 1.0) * FOCUS_GAP;
            p += ((tw / th) / aspects.get(i).copied().unwrap_or(TILE_ASPECT)).ln().abs();
            p += ((300.0 - tw).max(0.0) / 300.0 + (220.0 - th).max(0.0) / 220.0) * 1.2;
        }
        g.score = p / g.tiles.len() as f32 + g.holes as f32 * 1.5 + g.absorbed as f32 * 0.25 + g.clipped as f32 * 0.6;
        if best.as_ref().map(|b| g.score < b.0.score).unwrap_or(true) {
            best = Some((g, cols));
        } else if first.is_none() {
            first = Some((g, cols));
        }
    }
    best.or(first)
}

/// Try the cards' spans, then one row tall, then all 1x1: the first grid with no holes wins.
fn choose_grid(sizes: &[(f32, f32)], w: f32, h: f32) -> Option<(Grid, usize)> {
    let spans = intent_spans(sizes);
    let aspects: Vec<f32> = sizes.iter().map(|(a, b)| wanted_aspect(*a, *b)).collect();
    let variants = [
        spans.clone(),
        spans.iter().map(|s| Span { w: s.w, h: 1 }).collect::<Vec<_>>(),
        spans.iter().map(|_| Span { w: 1, h: 1 }).collect::<Vec<_>>(),
    ];
    let mut fallback = None;
    for v in variants {
        if let Some(g) = grid_for(&v, &aspects, w, h) {
            if g.0.holes == 0 {
                return Some(g);
            }
            if fallback.is_none() {
                fallback = Some(g);
            }
        }
    }
    fallback
}

// ---- the split tree

#[derive(Clone, Debug)]
enum Tree {
    Leaf(usize),
    /// `row`: kids side by side; else stacked.
    Split { row: bool, kids: Vec<Tree>, sizes: Vec<f32> },
}

/// Same-direction children merge into their parent; one child replaces its parent; sizes sum to 1.
fn normalize(t: Tree) -> Tree {
    match t {
        Tree::Leaf(_) => t,
        Tree::Split { row, kids, sizes } => {
            let n = kids.len();
            let mut nk = vec![];
            let mut ns = vec![];
            for (i, k) in kids.into_iter().enumerate() {
                let s = sizes.get(i).copied().filter(|s| *s > 0.0).unwrap_or(1.0 / n as f32);
                match normalize(k) {
                    Tree::Split { row: r2, kids: k2, sizes: s2 } if r2 == row => {
                        for (kk, ss) in k2.into_iter().zip(s2) {
                            nk.push(kk);
                            ns.push(s * ss);
                        }
                    }
                    other => {
                        nk.push(other);
                        ns.push(s);
                    }
                }
            }
            if nk.len() == 1 {
                return nk.pop().unwrap();
            }
            let sum: f32 = ns.iter().sum::<f32>().max(1e-6);
            Tree::Split { row, kids: nk, sizes: ns.into_iter().map(|s| s / sum).collect() }
        }
    }
}

/// Cut the packed grid where no tile crosses: columns first, then rows, recursively.
fn tree_from_tiles(tiles: &[Placed]) -> Option<Tree> {
    fn build(t: &[Placed], ids: &[usize], c0: usize, r0: usize, c1: usize, r1: usize) -> Option<Tree> {
        if ids.len() == 1 {
            return Some(Tree::Leaf(ids[0]));
        }
        for across_cols in [true, false] {
            let (lo, hi) = if across_cols { (c0, c1) } else { (r0, r1) };
            let cuts: Vec<usize> = (lo + 1..hi)
                .filter(|&s| {
                    ids.iter().all(|&i| {
                        let (start, span) = if across_cols { (t[i].c, t[i].w) } else { (t[i].r, t[i].h) };
                        start + span <= s || start >= s
                    })
                })
                .collect();
            if cuts.is_empty() {
                continue;
            }
            let mut bounds = vec![lo];
            bounds.extend(cuts);
            bounds.push(hi);
            let mut kids = vec![];
            let mut sizes = vec![];
            for win in bounds.windows(2) {
                let (a, b) = (win[0], win[1]);
                let sub: Vec<usize> = ids
                    .iter()
                    .copied()
                    .filter(|&i| {
                        let start = if across_cols { t[i].c } else { t[i].r };
                        start >= a && start < b
                    })
                    .collect();
                if sub.is_empty() {
                    continue;
                }
                let kid = if across_cols { build(t, &sub, a, r0, b, r1)? } else { build(t, &sub, c0, a, c1, b)? };
                kids.push(kid);
                sizes.push((b - a) as f32 / (hi - lo) as f32);
            }
            return Some(normalize(Tree::Split { row: across_cols, kids, sizes }));
        }
        None
    }
    if tiles.is_empty() {
        return None;
    }
    let c1 = tiles.iter().map(|t| t.c + t.w).max()?;
    let r1 = tiles.iter().map(|t| t.r + t.h).max()?;
    let ids: Vec<usize> = (0..tiles.len()).collect();
    build(tiles, &ids, 0, 0, c1, r1)
}

/// Rows of `cols` cards, evenly (the fallback when no grid fits).
fn grid_of(n: usize, cols: usize) -> Tree {
    let cols = cols.max(1);
    let mut rows = vec![];
    let mut i = 0;
    while i < n {
        let end = (i + cols).min(n);
        let kids: Vec<Tree> = (i..end).map(Tree::Leaf).collect();
        let k = kids.len();
        rows.push(Tree::Split { row: true, kids, sizes: vec![1.0 / k as f32; k] });
        i = end;
    }
    let k = rows.len();
    normalize(Tree::Split { row: false, kids: rows, sizes: vec![1.0 / k as f32; k] })
}

fn layout(t: &Tree, r: Rect, gap: f32, out: &mut Vec<(usize, Rect)>) {
    match t {
        Tree::Leaf(i) => out.push((*i, r)),
        Tree::Split { row, kids, sizes } => {
            let total = if *row { r.width() } else { r.height() };
            let room = (total - gap * (kids.len() as f32 - 1.0)).max(0.0);
            let mut at = if *row { r.min.x } else { r.min.y };
            for (k, s) in kids.iter().zip(sizes) {
                let len = room * s;
                let sub = if *row {
                    Rect::from_min_size(pos2(at, r.min.y), vec2(len, r.height()))
                } else {
                    Rect::from_min_size(pos2(r.min.x, at), vec2(r.width(), len))
                };
                layout(k, sub, gap, out);
                at += len + gap;
            }
        }
    }
}

/// The focus's box on the stage: a margin round it and the top band left for its own row.
pub fn focus_box(stage: Rect) -> Rect {
    Rect::from_min_size(
        pos2(stage.min.x + FOCUS_MARGIN, stage.min.y + FOCUS_BAND),
        vec2((stage.width() - FOCUS_MARGIN * 2.0).max(BOX_MIN), (stage.height() - FOCUS_BAND - FOCUS_MARGIN).max(BOX_MIN)),
    )
}

/// Tiles (screen px) for cards of these sizes, in their order.
pub fn tiles(stage: Rect, sizes: &[(f32, f32)]) -> Vec<Rect> {
    let n = sizes.len();
    if n == 0 {
        return vec![];
    }
    let bx = focus_box(stage);
    let grid = choose_grid(sizes, bx.width(), bx.height());
    let tree = match &grid {
        Some((g, _)) => tree_from_tiles(&g.tiles),
        None => None,
    }
    .unwrap_or_else(|| grid_of(n, grid.as_ref().map(|g| g.1).unwrap_or(((n as f32).sqrt().ceil()) as usize)));
    let mut out = vec![];
    layout(&tree, bx, FOCUS_GAP, &mut out);
    let mut rects = vec![Rect::NOTHING; n];
    for (i, r) in out {
        if i < n {
            rects[i] = r;
        }
    }
    rects
}

// ---- the other views (stage, strip, wall)

/// Stage: one main card large, the rest as thumbnails in up to three columns at the right.
/// Returns (main, slots).
pub fn stage_layout(bx: Rect, side: usize) -> (Rect, Vec<Rect>) {
    let n = FOCUS_GAP;
    if side < 1 {
        return (bx, vec![]);
    }
    let thumb = 148.0f32.min((bx.width() * 0.16).max(72.0));
    let (mut cols, mut rows, mut u) = (1usize, side, 1.0f32);
    for c in 1..=3usize {
        cols = c;
        rows = side.div_ceil(c);
        let p = bx.height() - (rows as f32 - 1.0) * n;
        let m = bx.width() - (c as f32 - 1.0) * n - n * 1.5;
        u = (p * m / (thumb * (rows as f32 * bx.height() + p * c as f32))).clamp(0.2, 1.0);
        if u >= 0.55 || c == 3 {
            break;
        }
    }
    let slot_w = thumb * u;
    let slot_h = thumb * u * bx.height() / (bx.width() - (cols as f32 * thumb * u + (cols as f32 - 1.0) * n) - n * 1.5);
    let side_w = cols as f32 * slot_w + (cols as f32 - 1.0) * n;
    let main = Rect::from_min_size(bx.min, vec2(bx.width() - side_w - n * 1.5, bx.height()));
    let x0 = bx.max.x - side_w;
    let y0 = bx.min.y + ((bx.height() - (rows as f32 * slot_h + (rows as f32 - 1.0) * n)) / 2.0).max(0.0);
    let slots = (0..side)
        .map(|k| Rect::from_min_size(pos2(x0 + (k / rows) as f32 * (slot_w + n), y0 + (k % rows) as f32 * (slot_h + n)), vec2(slot_w, slot_h)))
        .collect();
    (main, slots)
}

/// The narrowest a Strip column gets (FOCUS_STRIP_MIN).
pub const STRIP_MIN: f32 = 420.0;

/// Strip: full-height columns side by side, scrolled sideways when they don't fit.
/// Returns (columns before scrolling, the most it scrolls).
pub fn strip_layout(bx: Rect, count: usize) -> (Vec<Rect>, f32) {
    let n = FOCUS_GAP;
    let mut shown = (count.max(1)) as f32;
    if count > 1 && count as f32 * STRIP_MIN + (count as f32 - 1.0) * n > bx.width() {
        shown = ((bx.width() - STRIP_MIN / 2.0) / (STRIP_MIN + n)).floor().max(1.0) + 0.5;
    }
    let w = (bx.width() - n * (shown.ceil() - 1.0)) / shown;
    let cols = (0..count).map(|k| Rect::from_min_size(pos2(bx.min.x + k as f32 * (w + n), bx.min.y), vec2(w, bx.height()))).collect();
    let max = (count as f32 * (w + n) - n - bx.width()).max(0.0);
    (cols, max)
}

/// Wall: every card as a same-shaped thumbnail of the "open" size; a press opens one.
/// Returns (open rect, cells).
pub fn wall_layout(bx: Rect, count: usize) -> (Rect, Vec<Rect>) {
    let n = FOCUS_GAP;
    let s = (bx.width().min(bx.height()) * 0.04).round();
    let open = bx.shrink(s);
    if count < 1 {
        return (open, vec![]);
    }
    let aspect = open.width() / open.height();
    let mut best = (1usize, count, 0.0f32);
    for k in 1..=count {
        let p = count.div_ceil(k);
        let m = ((bx.width() - (k as f32 - 1.0) * n) / k as f32).min((bx.height() - (p as f32 - 1.0) * n) / p as f32 * aspect);
        if m > best.2 + 1e-6 {
            best = (k, p, m);
        }
    }
    let (cols, rows, w) = (best.0, best.1, best.2.max(1.0));
    let h = w / aspect;
    let x0 = bx.min.x + (bx.width() - (cols as f32 * w + (cols as f32 - 1.0) * n)) / 2.0;
    let y0 = bx.min.y + (bx.height() - (rows as f32 * h + (rows as f32 - 1.0) * n)) / 2.0;
    let cells = (0..count).map(|k| Rect::from_min_size(pos2(x0 + (k % cols) as f32 * (w + n), y0 + (k / cols) as f32 * (h + n)), vec2(w, h))).collect();
    (open, cells)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_cards_fill_the_box() {
        let stage = Rect::from_min_size(pos2(0.0, 0.0), vec2(1200.0, 800.0));
        let t = tiles(stage, &[(420.0, 540.0); 4]);
        assert_eq!(t.len(), 4);
        assert!(t.iter().all(|r| r.width() > 100.0 && r.height() > 100.0));
    }

    #[test]
    fn three_cards_in_two_columns_absorb_the_hole() {
        // 3 cards in 2 columns: the third spans the bottom row.
        let (placed, cells) = pack(&[Span { w: 1, h: 1 }; 3], 2);
        let g = fill_gaps(placed, cells, 2);
        assert_eq!(g.holes, 0);
        assert_eq!(g.tiles[2].w, 2);
    }
}
