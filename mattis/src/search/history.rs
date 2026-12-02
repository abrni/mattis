use mattis_types::{Piece, Square};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SearchHistory([[i32; 64]; 12]);

impl SearchHistory {
    const MAX_VAL: i32 = i16::MAX as i32;

    pub fn entry(&self, piece: Piece, square: Square) -> i32 {
        self.0[piece][square]
    }

    pub fn entry_mut(&mut self, piece: Piece, square: Square) -> &mut i32 {
        &mut self.0[piece][square]
    }

    pub fn update(&mut self, piece: Piece, square: Square, value: i32) {
        let entry = self.entry_mut(piece, square);
        *entry += value - *entry * value.abs() / Self::MAX_VAL;
    }
}

impl Default for SearchHistory {
    fn default() -> Self {
        Self([[0; 64]; 12])
    }
}
