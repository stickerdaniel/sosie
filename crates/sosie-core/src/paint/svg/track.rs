use super::canvas::Budget;
use super::path::{self, Curve};
use crate::paint::ImageError;
use tiny_skia::{Path, Point};

struct Chord {
    end: f32,
    curve: usize,
    to: f32,
}

pub(super) struct Track {
    curves: Vec<Curve>,
    chords: Vec<Chord>,
    start: Point,
    pub length: f32,
}

impl Track {
    pub fn new(
        path: &Path,
        weights: &[(usize, f32)],
        budget: &mut Budget,
    ) -> Result<Track, ImageError> {
        let mut track = Track {
            curves: Vec::new(),
            chords: Vec::new(),
            start: path.points().first().copied().unwrap_or_default(),
            length: 0.0,
        };
        for curve in path::curves(path, weights) {
            let (length, index) = (&mut track.length, track.curves.len());
            let chords = &mut track.chords;
            curve.chords(path::CHORD_ERROR, budget, &mut |chord, to| {
                if *length + chord > *length {
                    *length += chord;
                    chords.push(Chord {
                        end: *length,
                        curve: index,
                        to,
                    });
                }
            })?;
            track.curves.push(curve);
            budget.check_bytes(track.bytes())?;
        }
        Ok(track)
    }

    fn bytes(&self) -> u64 {
        let curves = std::mem::size_of_val(&self.curves[..]);
        (curves + std::mem::size_of_val(&self.chords[..])) as u64
    }

    pub fn at(&self, distance: f32) -> Option<(Point, f32)> {
        if !(0.0..=self.length).contains(&distance) {
            return None;
        }
        let i = self.chords.partition_point(|c| c.end < distance);
        let Some(chord) = self.chords.get(i) else {
            return Some((self.start, 0.0));
        };
        let before = i.checked_sub(1).map(|i| &self.chords[i]);
        let begin = before.map_or(0.0, |c| c.end);
        let from = before
            .filter(|c| c.curve == chord.curve)
            .map_or(0.0, |c| c.to);
        let t = from + (chord.to - from) * (distance - begin) / (chord.end - begin);
        let (point, along) = self.curves[chord.curve].at(t);
        Some((point, along.y.atan2(along.x).to_degrees()))
    }

    pub fn end(&self) -> Point {
        self.at(self.length).map_or(self.start, |(point, _)| point)
    }
}
