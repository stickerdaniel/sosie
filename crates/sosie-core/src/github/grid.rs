const MAX_COLUMNS: usize = 1_000;
pub(super) const MAX_SLOTS: usize = 1 << 18;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Span {
    pub columns: usize,
    pub rows: Option<usize>,
}

impl Span {
    pub const ONE: Span = Span {
        columns: 1,
        rows: Some(1),
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Spot {
    pub row: usize,
    pub column: usize,
    pub rows: usize,
    pub columns: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Edge {
    pub at: usize,
    pub from: usize,
    pub to: usize,
    pub faint: bool,
}

#[derive(Debug)]
pub(super) struct Grid {
    pub spots: Vec<Vec<Spot>>,
    pub columns: usize,
    slots: Option<Vec<Option<u32>>>,
}

impl Grid {
    pub fn plain(rows: impl IntoIterator<Item = usize>) -> Grid {
        let spots: Vec<Vec<Spot>> = rows
            .into_iter()
            .enumerate()
            .map(|(row, cells)| {
                let spot = |column| Spot {
                    row,
                    column,
                    rows: 1,
                    columns: 1,
                };
                (0..cells).map(spot).collect()
            })
            .collect();
        Grid {
            columns: spots.iter().map(Vec::len).max().unwrap_or(0),
            spots,
            slots: None,
        }
    }

    pub fn new(sections: &[Vec<Vec<Span>>], max_slots: usize) -> Option<Grid> {
        let lengths = || sections.iter().flatten().map(Vec::len);
        let ones = sections.iter().flatten().flatten().all(|s| *s == Span::ONE);
        if ones && lengths().all(|n| Some(n) == lengths().next()) {
            return Some(Grid::plain(lengths()));
        }
        let mut spots: Vec<Vec<Spot>> = Vec::new();
        let mut taken: Vec<usize> = Vec::new();
        for section in sections {
            let end = spots.len() + section.len();
            for cells in section {
                let row = spots.len();
                let mut at = 0;
                let mut placed = Vec::with_capacity(cells.len());
                for span in cells {
                    while taken.get(at).is_some_and(|&until| until > row) {
                        at += 1;
                    }
                    let columns = span.columns.clamp(1, MAX_COLUMNS);
                    let rows = span.rows.unwrap_or(usize::MAX).clamp(1, end - row);
                    let next = at + columns;
                    if next > MAX_COLUMNS {
                        return None;
                    }
                    taken.resize(taken.len().max(next), 0);
                    if taken[at..next].iter().any(|&until| until > row) {
                        return None;
                    }
                    taken[at..next].fill(row + rows);
                    placed.push(Spot {
                        row,
                        column: at,
                        rows,
                        columns,
                    });
                    at = next;
                }
                spots.push(placed);
            }
        }
        let mut starts: Vec<usize> = spots.iter().flatten().map(|s| s.column).collect();
        starts.sort_unstable();
        starts.dedup();
        let before = |column: usize| starts.partition_point(|&start| start < column);
        for spot in spots.iter_mut().flatten() {
            let from = before(spot.column);
            spot.columns = before(spot.column + spot.columns) - from;
            spot.column = from;
        }
        let columns = starts.len();
        if spots.len() * columns > max_slots {
            return None;
        }
        let mut slots = vec![None; spots.len() * columns];
        for (cell, spot) in (0..).zip(spots.iter().flatten()) {
            for row in spot.row..spot.row + spot.rows {
                let at = row * columns + spot.column;
                slots[at..at + spot.columns].fill(Some(cell));
            }
        }
        Some(Grid {
            spots,
            columns,
            slots: Some(slots),
        })
    }

    pub fn is_plain(&self) -> bool {
        self.slots.is_none()
    }

    pub fn size(&self) -> usize {
        self.slots.as_ref().map_or(0, Vec::len)
    }

    fn slot(&self, row: Option<usize>, column: Option<usize>) -> Option<u32> {
        let (row, column) = (row?, column?);
        if row >= self.spots.len() || column >= self.columns {
            return None;
        }
        self.slots.as_ref()?[row * self.columns + column]
    }

    pub fn across(&self) -> Vec<Edge> {
        let rows = self.spots.len();
        edges(rows, self.columns, |at, column| {
            let above = self.slot(at.checked_sub(1), Some(column));
            let below = self.slot(Some(at), Some(column));
            match (above, below) {
                (None, None) => (at < rows).then_some(true),
                _ => (above != below).then_some(false),
            }
        })
    }

    pub fn down(&self) -> Vec<Edge> {
        edges(self.columns, self.spots.len(), |at, row| {
            let left = self.slot(Some(row), at.checked_sub(1));
            let right = self.slot(Some(row), Some(at));
            (left != right).then_some(false)
        })
    }

    pub fn heights(&self, cells: &[Vec<f32>]) -> Vec<f32> {
        let mut rows = vec![0.0_f32; self.spots.len()];
        let mut starts = vec![false; rows.len()];
        let mut tall: Vec<(Spot, f32)> = Vec::new();
        let spots = self.spots.iter().flatten();
        for (&spot, &height) in spots.zip(cells.iter().flatten()) {
            if spot.rows == 1 {
                rows[spot.row] = rows[spot.row].max(height);
            } else {
                starts[spot.row] = true;
                tall.push((spot, height));
            }
        }
        tall.sort_by_key(|(spot, _)| spot.rows);
        for (spot, height) in tall {
            let range = spot.row..spot.row + spot.rows;
            stretch(&mut rows[range.clone()], &starts[range], height);
        }
        rows
    }
}

fn edges(lines: usize, length: usize, kind: impl Fn(usize, usize) -> Option<bool>) -> Vec<Edge> {
    let mut out: Vec<Edge> = Vec::new();
    for at in 0..=lines {
        for i in 0..length {
            let Some(faint) = kind(at, i) else {
                continue;
            };
            match out.last_mut() {
                Some(e) if (e.at, e.to, e.faint) == (at, i, faint) => e.to += 1,
                _ => out.push(Edge {
                    at,
                    from: i,
                    to: i + 1,
                    faint,
                }),
            }
        }
    }
    out
}

fn stretch(rows: &mut [f32], starts: &[bool], height: f32) {
    let total: f32 = rows.iter().sum();
    let extra = height - total;
    if extra <= 0.0 {
        return;
    }
    let own: Vec<usize> = (1..rows.len()).filter(|&i| starts[i]).collect();
    let (grown, weight): (Vec<usize>, f32) = if !own.is_empty() {
        (own, 0.0)
    } else if total > 0.0 {
        ((0..rows.len()).filter(|&i| rows[i] > 0.0).collect(), total)
    } else {
        (vec![rows.len() - 1], 0.0)
    };
    let mut rest = extra;
    for &i in &grown {
        let part = match weight > 0.0 {
            true => rows[i] * extra / weight,
            false => extra / grown.len() as f32,
        };
        let part = (part * 64.0).floor() / 64.0;
        rows[i] += part;
        rest -= part;
    }
    if let Some(&last) = grown.last() {
        rows[last] += rest;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spans(rows: &[&[(usize, usize)]]) -> Vec<Vec<Span>> {
        rows.iter()
            .map(|row| {
                row.iter()
                    .map(|&(columns, rows)| Span {
                        columns,
                        rows: (rows > 0).then_some(rows),
                    })
                    .collect()
            })
            .collect()
    }

    fn places(grid: &Grid) -> Vec<(usize, usize, usize, usize)> {
        let spots = grid.spots.iter().flatten();
        spots
            .map(|s| (s.row, s.column, s.rows, s.columns))
            .collect()
    }

    #[test]
    fn a_cell_takes_the_first_free_column_and_ends_with_its_section() {
        let head = spans(&[&[(1, 3), (1, 1)]]);
        let body = spans(&[&[(1, 0), (1, 1)], &[(1, 1)]]);
        let grid = Grid::new(&[head, body], MAX_SLOTS).unwrap();
        assert_eq!(
            places(&grid),
            [
                (0, 0, 1, 1),
                (0, 1, 1, 1),
                (1, 0, 2, 1),
                (1, 1, 1, 1),
                (2, 1, 1, 1)
            ]
        );
    }

    #[test]
    fn a_column_without_a_first_cell_is_no_column() {
        let grid = Grid::new(&[spans(&[&[(1, 1), (1, 1)], &[(900, 1)]])], MAX_SLOTS).unwrap();
        assert_eq!(grid.columns, 2);
        assert_eq!(places(&grid)[2], (1, 0, 1, 2));
    }

    #[test]
    fn overlapping_cells_and_huge_tables_have_no_grid() {
        assert!(Grid::new(&[spans(&[&[(1, 1), (1, 2)], &[(2, 1)]])], MAX_SLOTS).is_none());
        assert!(Grid::new(&[spans(&[&[(600, 1), (600, 1)]])], MAX_SLOTS).is_none());
        let wide: Vec<(usize, usize)> = vec![(1, 1); 900];
        let mut rows: Vec<&[(usize, usize)]> = vec![&[(1, 1)]; 2_000];
        rows[0] = &wide;
        assert!(Grid::new(&[spans(&rows)], MAX_SLOTS).is_none());
        let same: Vec<&[(usize, usize)]> = vec![&wide; 2_000];
        assert!(Grid::new(&[spans(&same)], MAX_SLOTS).is_some_and(|g| g.is_plain()));
    }
}
