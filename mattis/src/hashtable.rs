use crate::{board::Board, chess_move::ChessMove};
use mattis_types::Eval;
use smallvec::SmallVec;
use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};

pub type PrincipalVariation = SmallVec<[ChessMove; 10]>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum EntryType {
    #[default]
    Exact,
    Alpha,
    Beta,
}

pub enum Probe {
    NoHit,         // We have no hit in the table
    Pv(ChessMove), // We do have a hit in the table, but it is not exact and does not cause a branch cutoff
    CutOff(Eval),  // We have a successful hit, that was exact or causes a branch cutoff
}

#[derive(Debug, Default)]
struct Entry {
    key: AtomicU64,
    data: AtomicPackedData,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Data {
    pub score: Eval,
    pub cmove: ChessMove,
    pub depth: u8,
    pub kind: EntryType,
    pub age: u8,
    pub signature: u16,
}

impl Data {
    fn pack(self) -> PackedData {
        PackedData(
            self.score.inner() as u16 as u64
                | (self.cmove.into_inner() as u64) << 16
                | (self.depth as u64) << 32
                | (self.kind as u64) << 40
                | ((self.age & 0x3F) as u64) << 42
                | (self.signature as u64) << 48,
        )
    }

    fn unpack(packed: PackedData) -> Self {
        let packed = packed.0;
        Self {
            score: Eval::from(packed as u16 as i16),
            cmove: ChessMove::from_raw_value((packed >> 16) as u16),
            depth: (packed >> 32) as u8,
            // Safety: The packed value can only be created from valid Data
            kind: unsafe { std::mem::transmute::<u8, EntryType>(((packed >> 40) & 0x3) as u8) },
            age: (packed >> 42) as u8 & 0x3F,
            signature: (packed >> 48) as u16,
        }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct PackedData(u64);

#[derive(Debug, Default)]
struct AtomicPackedData(AtomicU64);

impl AtomicPackedData {
    pub fn load(&self, ordering: Ordering) -> PackedData {
        PackedData(self.0.load(ordering))
    }

    pub fn store(&self, v: PackedData, ordering: Ordering) {
        self.0.store(v.0, ordering)
    }
}

impl Entry {
    /// Stores the given data in the the table entry.
    fn store(&self, key: u64, data: Data) {
        let data = data.pack();
        self.key.store(key ^ data.0, Ordering::Relaxed);
        self.data.store(data, Ordering::Relaxed);
    }

    /// Try to load the data from the table entry.
    ///
    /// Loading fails, if the given `key` does not match the stored key.
    /// In that case, the entry is either empty or contains data associated with a different key.
    fn load(&self, key: u64) -> Option<Data> {
        let data = self.data.load(Ordering::Relaxed);
        let stored_key = self.key.load(Ordering::Relaxed);

        if stored_key ^ data.0 == key {
            Some(Data::unpack(data))
        } else {
            None
        }
    }

    // Loads the stored data unconditionally without validating the position key.
    fn load_unchecked(&self) -> Data {
        Data::unpack(self.data.load(Ordering::Relaxed))
    }
}

pub struct TranspositionTable {
    data: Box<[Entry]>,
    shift: u32,
    current_age: AtomicU8,
}

impl TranspositionTable {
    pub fn new(size_mb: usize) -> Self {
        assert!(size_mb != 0, "Cannot create a zero sized hashtable");

        let size_mb = size_mb.next_power_of_two();
        let byte_size = size_mb * 1024 * 1024;
        let entry_size = std::mem::size_of::<Entry>();
        let capacity = byte_size / entry_size;
        let shift = 64 - capacity.trailing_zeros();

        let mut data = Vec::with_capacity(capacity);
        data.resize_with(capacity, Default::default);
        let data = data.into_boxed_slice();

        Self { data, shift, current_age: AtomicU8::new(0) }
    }

    #[allow(clippy::len_without_is_empty)]
    pub fn len(&self) -> usize {
        self.data.len()
    }

    pub fn reset(&self) {
        self.current_age.store(0, Ordering::Relaxed);
        for entry in self.data.iter() {
            entry.key.store(0, Ordering::Relaxed);
            entry.data.store(PackedData::default(), Ordering::Relaxed);
        }
    }

    #[inline(always)]
    fn index(&self, key: u64) -> usize {
        (key >> self.shift) as usize
    }

    #[inline(always)]
    fn entry(&self, key: u64) -> &Entry {
        let index = self.index(key);

        // Safety: index is always in range
        unsafe { self.data.get_unchecked(index) }
    }

    #[inline(always)]
    pub fn load(&self, key: u64) -> Option<Data> {
        self.entry(key).load(key)
    }

    #[inline(always)]
    pub fn load_move(&self, key: u64) -> Option<ChessMove> {
        self.load(key).map(|data| data.cmove)
    }

    pub fn store(&self, board: &Board, score: Eval, cmove: ChessMove, depth: u8, kind: EntryType) {
        // Load currently stored data
        let table_entry = self.entry(board.position_key);
        let entry_data = table_entry.load_unchecked();
        let current_age = self.current_age.load(Ordering::Relaxed);

        let is_same_position = entry_data.signature == board.position_key as u16;
        let is_same_age = entry_data.age == current_age;

        let keep_old =
            // Option 1: the position is already stored in this slot. Keep the old data if:
            // - the new data is not from a more recent age
            // - and the new data does not have at least the same or higher depth
            // - and the new data is not an exact score
            (is_same_position && is_same_age && entry_data.depth > depth && kind != EntryType::Exact)
            // Option 2: the new position is different (either a collision or a vacant entry). Keep the old data if:
            // - the new data is not from a more recent age
            // - and the new data does not have at least the same or higher depth
            || (!is_same_position && is_same_age && entry_data.depth > depth);

        if keep_old {
            return;
        }

        // Adjust the score, if its a mate score.
        // The mate score is always relative to the root position (i.e. how many moves away from the root).
        // That also means, the current ply does not necesarily match the mate score
        // (e.g. we might store a score of 'mate in 6 ply' at depth 4).
        // When we later access this data, we might
        //     a) have a different root position or
        //     b) be at a different position in the search tree (the same position can be reached at different ply).
        // This means we have to adjust the mate score before storing and after loading it, to ensure accuracy.
        let score = if score.is_mate() {
            score + board.ply as i16 * score.inner().signum()
        } else {
            score
        };

        let new_data = Data {
            score,
            cmove,
            depth,
            kind,
            age: current_age,
            signature: board.position_key as u16,
        };

        table_entry.store(board.position_key, new_data);
    }

    pub fn probe(&self, board: &Board, alpha: Eval, beta: Eval, depth: u8) -> Probe {
        // Try to load data from the table.
        // Loading `None` means, either there is no data or the data has been corrupted.
        // Either way, we just return `NoHit`.
        let Some(data) = self.load(board.position_key) else { return Probe::NoHit };

        // If the stored data is from a lower depth than we are requesting, it cannot be used for a branch-cutoff.
        // Just return the move as a pv move for move ordering.
        if data.depth < depth {
            return Probe::Pv(data.cmove);
        }

        // Adjust the score, if its a mate score.
        // See the corresponding comment in the `store`-function for an explanation.
        let score = if data.score.is_mate() {
            data.score - board.ply as i16 * data.score.inner().signum()
        } else {
            data.score
        };

        // Depending on the entry kind, we return a pv move or a cutoff. Exact entrys can always yield a cutoff.
        // Alpha and beta entries only yield cutoffs, if the score is outside the corresponding bound.
        match data.kind {
            EntryType::Alpha if score <= alpha => Probe::CutOff(alpha),
            EntryType::Beta if score >= beta => Probe::CutOff(beta),
            EntryType::Exact => Probe::CutOff(score),
            _ => Probe::Pv(data.cmove),
        }
    }

    pub fn next_age(&self) {
        self.current_age
            .update(Ordering::Relaxed, Ordering::Relaxed, |age| (age + 1) & 0x3F);
    }

    pub fn pv(&self, board: &mut Board, depth: usize, first: Option<ChessMove>) -> PrincipalVariation {
        let mut pv = PrincipalVariation::new();

        if depth == 0 {
            return pv;
        }

        if let Some(first) = first {
            pv.push(first);
            assert!(board.make_move(first), "Invalid first move in pv line");
        }

        while pv.len() < depth {
            // Stop, when a drawn position is reached.
            if !pv.is_empty() && (board.is_repetition() || board.fifty_move >= 100) {
                break;
            }

            let Some(data) = self.load(board.position_key) else { break };

            if data.kind != EntryType::Exact || data.cmove.is_nomove() || !board.make_move(data.cmove) {
                break;
            }

            pv.push(data.cmove);
        }

        for _ in 0..pv.len() {
            board.take_move();
        }

        pv
    }
}

#[cfg(test)]
mod test {
    use super::EntryType;
    use crate::{
        board::Board,
        chess_move::ChessMove,
        hashtable::{Data, Entry, TranspositionTable},
    };
    use mattis_types::Eval;

    #[test]
    fn size_of_entry() {
        let entry = Entry::default();
        let data = Data::default().pack();

        assert_eq!(std::mem::size_of_val(&data), 8);
        assert_eq!(std::mem::size_of_val(&entry), 16);
    }

    #[test]
    fn size_of_new_table() {
        for size_mb in [2, 8, 32, 128, 512] {
            let table = TranspositionTable::new(size_mb);
            let byte_size = size_mb * 1024 * 1024;
            let data = &*table.data;
            assert_eq!(std::mem::size_of_val(data), byte_size);
            assert_eq!(table.len(), table.data.len());
            assert_eq!(table.len() * std::mem::size_of::<Entry>(), byte_size);
        }
    }

    #[test]
    #[should_panic = "Cannot create a zero sized hashtable"]
    fn try_create_zero_sized() {
        TranspositionTable::new(0);
    }

    #[test]
    fn store_any_key() {
        for size_mb in [2, 4, 8, 16, 32] {
            let table = TranspositionTable::new(size_mb);
            let board = Board::from_fen("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1").unwrap();

            for _ in 0..table.len() {
                table.store(
                    &board,
                    Eval::default(),
                    ChessMove::default(),
                    u8::default(),
                    EntryType::default(),
                );
            }
        }
    }

    #[test]
    fn encode_decode_entry() {
        let key: u64 = rand::random();
        let data = Data {
            score: rand::random(),
            cmove: ChessMove::default(),
            depth: rand::random(),
            kind: EntryType::Alpha,
            age: rand::random::<u8>() & 0x3F,
            signature: key as u16,
        };

        let entry = Entry::default();
        entry.store(key, data);
        let Some(loaded_data) = entry.load(key) else { panic!("Could not load data.") };
        assert_eq!(data, loaded_data);
    }

    #[test]
    fn decode_entry_with_different_key() {
        let key1: u64 = rand::random();
        let key2: u64 = rand::random();

        let data = Data {
            score: rand::random(),
            cmove: ChessMove::default(),
            depth: rand::random(),
            kind: EntryType::Alpha,
            age: rand::random::<u8>() & 0x3F,
            signature: key1 as u16,
        };

        let entry = Entry::default();
        entry.store(key1, data);
        assert_eq!(entry.load(key2), None);
    }
}
