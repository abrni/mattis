use crate::{
    board::Board,
    tables::{BLACK_PAWN_PASSED_MASKS, FILE_BITBOARDS, ISOLATED_PAWN_MASKS, WHITE_PAWN_PASSED_MASKS},
};
use mattis_types::{Color, Eval, Piece, PieceType, Square};

// First and last entry should never be used, because pawns cant be on the first or last rank
#[rustfmt::skip]
const PASSED_PAWN_BONUS: [TaperedEval; 8] = [
    TaperedEval { opening:  0, endgame:  0 },
    TaperedEval { opening:  0, endgame:  5 },
    TaperedEval { opening:  0, endgame: 10 },
    TaperedEval { opening:  5, endgame: 20 },
    TaperedEval { opening: 15, endgame: 35 },
    TaperedEval { opening: 25, endgame: 60 },
    TaperedEval { opening: 40, endgame: 90 },
    TaperedEval { opening:  0, endgame:  0 },
];

const MAX_PHASE: i32 = 24;

const ISOLATED_PAWN_PENALTY: TaperedEval = TaperedEval { opening: -10, endgame: -15 };
const ROOK_ON_OPEN_FILE_BONUS: TaperedEval = TaperedEval { opening: 30, endgame: 10 };
const ROOK_ON_SEMI_OPEN_FILE_BONUS: TaperedEval = TaperedEval { opening: 15, endgame: 10 };
const QUEEN_ON_OPEN_FILE_BONUS: TaperedEval = TaperedEval { opening: 5, endgame: 5 };
const QUEEN_ON_SEMI_OPEN_FILE_BONUS: TaperedEval = TaperedEval { opening: 3, endgame: 3 };
const BISHOP_PAIR_BONUS: TaperedEval = TaperedEval { opening: 30, endgame: 50 };

#[rustfmt::skip]
const PIECE_VALUES: [TaperedEval; 6] = [
    TaperedEval { opening:   82, endgame:  94 }, // Pawn
    TaperedEval { opening:  337, endgame: 281 }, // Knight
    TaperedEval { opening:  365, endgame: 297 }, // Bishop
    TaperedEval { opening:  477, endgame: 512 }, // Rook
    TaperedEval { opening: 1025, endgame: 936 }, // Queen
    TaperedEval { opening:    0, endgame:   0 }, // King
];

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
struct TaperedEval {
    opening: i32,
    endgame: i32,
}

impl std::ops::Add for TaperedEval {
    type Output = Self;

    fn add(self, rhs: Self) -> Self::Output {
        Self { opening: self.opening + rhs.opening, endgame: self.endgame + rhs.endgame }
    }
}

impl std::ops::Sub for TaperedEval {
    type Output = Self;

    fn sub(self, rhs: Self) -> Self::Output {
        Self { opening: self.opening - rhs.opening, endgame: self.endgame - rhs.endgame }
    }
}

impl std::ops::Mul<i32> for TaperedEval {
    type Output = Self;

    fn mul(self, rhs: i32) -> Self::Output {
        Self { opening: self.opening * rhs, endgame: self.endgame * rhs }
    }
}

impl std::ops::AddAssign for TaperedEval {
    fn add_assign(&mut self, rhs: Self) {
        *self = *self + rhs;
    }
}

impl std::ops::SubAssign for TaperedEval {
    fn sub_assign(&mut self, rhs: Self) {
        *self = *self - rhs;
    }
}

impl std::iter::Sum for TaperedEval {
    fn sum<I: Iterator<Item = Self>>(iter: I) -> Self {
        iter.fold(TaperedEval::default(), |acc, value| acc + value)
    }
}

pub fn evaluation(board: &Board) -> Eval {
    if is_draw_by_material(board) {
        return Eval::DRAW;
    }

    let my_color = board.color;
    let op_color = board.color.flipped();

    // STEP 1: Just use the material value for both sides
    let mut eval = TaperedEval::default();

    for piece_type in PieceType::ALL {
        let my_value = board.count_pieces[Piece::new(piece_type, my_color)] as i32;
        let op_value = board.count_pieces[Piece::new(piece_type, op_color)] as i32;
        let difference = my_value - op_value;
        eval += PIECE_VALUES[piece_type] * difference;
    }
    // STEP 2: Use piece-square tables for each and add the results to the eval
    // - the current color uses the just the plain tables, the other sides uses them mirrored
    // - the king uses a different table in the endgame

    let (my_fn, op_fn): (PieceSquareFn, PieceSquareFn) = match my_color {
        Color::White => (piece_square, piece_square_mirrored),
        Color::Black => (piece_square_mirrored, piece_square),
    };

    eval += my_fn(
        Piece::new(PieceType::Pawn, my_color),
        board,
        &PAWN_OPENING_SQUARE_TABLE,
        &PAWN_ENDGAME_SQUARE_TABLE,
    );
    eval += my_fn(
        Piece::new(PieceType::Knight, my_color),
        board,
        &KNIGHT_OPENING_SQUARE_TABLE,
        &KNIGHT_ENDGAME_SQUARE_TABLE,
    );
    eval += my_fn(
        Piece::new(PieceType::Bishop, my_color),
        board,
        &BISHOP_OPENING_SQUARE_TABLE,
        &BISHOP_ENDGAME_SQUARE_TABLE,
    );
    eval += my_fn(
        Piece::new(PieceType::Rook, my_color),
        board,
        &ROOK_OPENING_SQUARE_TABLE,
        &ROOK_ENDGAME_SQUARE_TABLE,
    );
    eval += my_fn(
        Piece::new(PieceType::Queen, my_color),
        board,
        &QUEEN_OPENING_SQUARE_TABLE,
        &QUEEN_ENDGAME_SQUARE_TABLE,
    );
    eval += my_fn(
        Piece::new(PieceType::King, my_color),
        board,
        &KING_OPENING_SQUARE_TABLE,
        &KING_ENDGAME_SQUARE_TABLE,
    );

    eval -= op_fn(
        Piece::new(PieceType::Pawn, op_color),
        board,
        &PAWN_OPENING_SQUARE_TABLE,
        &PAWN_ENDGAME_SQUARE_TABLE,
    );
    eval -= op_fn(
        Piece::new(PieceType::Knight, op_color),
        board,
        &KNIGHT_OPENING_SQUARE_TABLE,
        &KNIGHT_ENDGAME_SQUARE_TABLE,
    );
    eval -= op_fn(
        Piece::new(PieceType::Bishop, op_color),
        board,
        &BISHOP_OPENING_SQUARE_TABLE,
        &BISHOP_ENDGAME_SQUARE_TABLE,
    );
    eval -= op_fn(
        Piece::new(PieceType::Rook, op_color),
        board,
        &ROOK_OPENING_SQUARE_TABLE,
        &ROOK_ENDGAME_SQUARE_TABLE,
    );
    eval -= op_fn(
        Piece::new(PieceType::Queen, op_color),
        board,
        &QUEEN_OPENING_SQUARE_TABLE,
        &QUEEN_ENDGAME_SQUARE_TABLE,
    );
    eval -= op_fn(
        Piece::new(PieceType::King, op_color),
        board,
        &KING_OPENING_SQUARE_TABLE,
        &KING_ENDGAME_SQUARE_TABLE,
    );

    // STEP 3: Apply penalties for isolated pawns & passed pawns

    let (my_passed_masks, op_passed_masks) = match my_color {
        Color::White => (WHITE_PAWN_PASSED_MASKS, BLACK_PAWN_PASSED_MASKS),
        Color::Black => (BLACK_PAWN_PASSED_MASKS, WHITE_PAWN_PASSED_MASKS),
    };

    let bb_my_pawns = board.bitboards[Piece::new(PieceType::Pawn, my_color)];
    let bb_op_pawns = board.bitboards[Piece::new(PieceType::Pawn, op_color)];

    for square in bb_my_pawns.iter_bit_indices() {
        if ISOLATED_PAWN_MASKS[square].intersection(bb_my_pawns).is_empty() {
            eval += ISOLATED_PAWN_PENALTY;
        }

        if my_passed_masks[square].intersection(bb_op_pawns).is_empty() {
            eval += PASSED_PAWN_BONUS[square.relative_rank(my_color)];
        }
    }

    for square in bb_op_pawns.iter_bit_indices() {
        if ISOLATED_PAWN_MASKS[square].intersection(bb_op_pawns).is_empty() {
            eval -= ISOLATED_PAWN_PENALTY;
        }

        if op_passed_masks[square].intersection(bb_my_pawns).is_empty() {
            eval -= PASSED_PAWN_BONUS[square.relative_rank(op_color)];
        }
    }

    // STEP 4: Apply bonuses for rooks & queens on open files
    let bb_all_pawns = bb_my_pawns.union(bb_op_pawns);

    for square in board.bitboards[Piece::new(PieceType::Rook, my_color)].iter_bit_indices() {
        let file = square.file();
        if bb_all_pawns.intersection(FILE_BITBOARDS[file]).is_empty() {
            eval += ROOK_ON_OPEN_FILE_BONUS;
        } else if bb_my_pawns.intersection(FILE_BITBOARDS[file]).is_empty() {
            eval += ROOK_ON_SEMI_OPEN_FILE_BONUS;
        }
    }

    for square in board.bitboards[Piece::new(PieceType::Rook, op_color)].iter_bit_indices() {
        let file = square.file();
        if bb_all_pawns.intersection(FILE_BITBOARDS[file]).is_empty() {
            eval -= ROOK_ON_OPEN_FILE_BONUS;
        } else if bb_op_pawns.intersection(FILE_BITBOARDS[file]).is_empty() {
            eval -= ROOK_ON_SEMI_OPEN_FILE_BONUS;
        }
    }

    for square in board.bitboards[Piece::new(PieceType::Queen, my_color)].iter_bit_indices() {
        let file = square.file();
        if bb_all_pawns.intersection(FILE_BITBOARDS[file]).is_empty() {
            eval += QUEEN_ON_OPEN_FILE_BONUS;
        } else if bb_my_pawns.intersection(FILE_BITBOARDS[file]).is_empty() {
            eval += QUEEN_ON_SEMI_OPEN_FILE_BONUS;
        }
    }

    for square in board.bitboards[Piece::new(PieceType::Queen, op_color)].iter_bit_indices() {
        let file = square.file();
        if bb_all_pawns.intersection(FILE_BITBOARDS[file]).is_empty() {
            eval -= QUEEN_ON_OPEN_FILE_BONUS;
        } else if bb_op_pawns.intersection(FILE_BITBOARDS[file]).is_empty() {
            eval -= QUEEN_ON_SEMI_OPEN_FILE_BONUS;
        }
    }

    // STEP 5: Apply a bonus for the bishop pair
    if board.bitboards[Piece::new(PieceType::Bishop, my_color)].bit_count() >= 2 {
        eval += BISHOP_PAIR_BONUS;
    }

    if board.bitboards[Piece::new(PieceType::Bishop, op_color)].bit_count() >= 2 {
        eval -= BISHOP_PAIR_BONUS;
    }

    let phase = game_phase(board);
    let blended = (eval.opening * phase + eval.endgame * (MAX_PHASE - phase)) / MAX_PHASE;
    Eval::from(blended as i16)
}

fn game_phase(board: &Board) -> i32 {
    let count = |piece_type| {
        let white = board.count_pieces[Piece::new(piece_type, Color::White)];
        let black = board.count_pieces[Piece::new(piece_type, Color::Black)];
        (white + black) as i32
    };

    let phase = count(PieceType::Knight)
        + count(PieceType::Bishop)
        + 2 * count(PieceType::Rook)
        + 4 * count(PieceType::Queen);

    i32::min(phase, MAX_PHASE)
}

type PieceSquareFn = fn(Piece, &Board, &[i16; 64], &[i16; 64]) -> TaperedEval;

fn piece_square(piece: Piece, board: &Board, opening: &[i16; 64], endgame: &[i16; 64]) -> TaperedEval {
    board.bitboards[piece]
        .iter_bit_indices()
        .map(|square| TaperedEval { opening: opening[square] as i32, endgame: endgame[square] as i32 })
        .sum()
}

fn piece_square_mirrored(
    piece: Piece,
    board: &Board,
    opening: &[i16; 64],
    endgame: &[i16; 64],
) -> TaperedEval {
    board.bitboards[piece]
        .iter_bit_indices()
        .map(|square| TaperedEval {
            opening: opening[INDEX_MIRROR[square]] as i32,
            endgame: endgame[INDEX_MIRROR[square]] as i32,
        })
        .sum()
}

fn is_draw_by_material(board: &Board) -> bool {
    let white_queens = board.count_pieces[Piece::WhiteQueen];
    let white_rooks = board.count_pieces[Piece::WhiteRook];
    let white_knights = board.count_pieces[Piece::WhiteKnight];
    let white_bishops = board.count_pieces[Piece::WhiteBishop];
    let white_pawns = board.count_pieces[Piece::WhitePawn];
    let white_minors = board.count_minor_pieces[Color::White]; // Knights + Bishops

    let black_queens = board.count_pieces[Piece::BlackQueen];
    let black_rooks = board.count_pieces[Piece::BlackRook];
    let black_knights = board.count_pieces[Piece::BlackKnight];
    let black_bishops = board.count_pieces[Piece::BlackBishop];
    let black_pawns = board.count_pieces[Piece::BlackPawn];
    let black_minors = board.count_minor_pieces[Color::Black]; // Knights + Bishops

    // Any Queens or Pawns on Board --> no draw
    if white_queens + black_queens + white_pawns + black_pawns != 0 {
        return false;
    }

    // If any Side has more than one Rook --> no draw
    if white_rooks > 1 || black_rooks > 1 {
        return false;
    }

    // No Side has enough material Advantage
    if white_rooks == 1 && black_rooks == 1 && white_minors < 2 && black_minors < 2 {
        return true;
    }

    // Only Rook against only 1 or 2 Minor pieces (White Perspective)
    if white_rooks == 1 && black_rooks == 0 && white_minors == 0 && [1, 2].contains(&black_minors) {
        return true;
    }

    // Only Rook against only 1 or 2 Minor pieces (Black Perspective)
    if black_rooks == 1 && white_rooks == 0 && black_minors == 0 && [1, 2].contains(&white_minors) {
        return true;
    }

    // At this point, we checked all possible draws with rooks
    // All other draws by material contain no rooks
    if black_rooks + white_rooks > 0 {
        return false;
    }

    // Only a few knights on board is a draw
    if white_bishops + black_bishops == 0 && white_knights < 3 && black_knights < 3 {
        return true;
    }

    // There are only a few bishops neither side has significantly more bishops than the other
    if white_knights + black_knights == 0 && usize::abs_diff(white_bishops, black_bishops) < 2 {
        return true;
    }

    if ((white_knights < 3 && white_bishops == 0) || (white_bishops == 1 && white_knights == 0))
        && ((black_knights < 3 && black_bishops == 0) || (black_bishops == 1 && black_knights == 0))
    {
        return true;
    }

    false
}

// ---------------------------------------------------------------------------------------------------------------------
// ---------------------------------------------------------------------------------------------------------------------
// TABLES --------------------------------------------------------------------------------------------------------------
// ---------------------------------------------------------------------------------------------------------------------
// ---------------------------------------------------------------------------------------------------------------------

#[rustfmt::skip]
const INDEX_MIRROR: [Square; 64] = { use Square::*; [
    A8, B8, C8, D8, E8, F8, G8, H8,
    A7, B7, C7, D7, E7, F7, G7, H7,
    A6, B6, C6, D6, E6, F6, G6, H6,
    A5, B5, C5, D5, E5, F5, G5, H5,
    A4, B4, C4, D4, E4, F4, G4, H4,
    A3, B3, C3, D3, E3, F3, G3, H3,
    A2, B2, C2, D2, E2, F2, G2, H2,
    A1, B1, C1, D1, E1, F1, G1, H1,
]};

#[rustfmt::skip]
const PAWN_OPENING_SQUARE_TABLE: [i16; 64] = [
       0,   0,   0,   0,   0,   0,   0,   0, // 1
     -35,  -1, -20, -23, -15,  24,  38, -22, // 2
     -26,  -4,  -4, -10,   3,   3,  33, -12, // 3
     -27,  -2,  -5,  12,  17,   6,  10, -25, // 4
     -14,  13,   6,  21,  23,  12,  17, -23, // 5
      -6,   7,  26,  31,  65,  56,  25, -20, // 6
      98, 134,  61,  95,  68, 126,  34, -11, // 7
       0,   0,   0,   0,   0,   0,   0,   0, // 8
];

#[rustfmt::skip]
const PAWN_ENDGAME_SQUARE_TABLE: [i16; 64] = [
       0,   0,   0,   0,   0,   0,   0,   0, // 1
      13,   8,   8,  10,  13,   0,   2,  -7, // 2
       4,   7,  -6,   1,   0,  -5,  -1,  -8, // 3
      13,   9,  -3,  -7,  -7,  -8,   3,  -1, // 4
      32,  24,  13,   5,  -2,   4,  17,  17, // 5
      94, 100,  85,  67,  56,  53,  82,  84, // 6
     178, 173, 158, 134, 147, 132, 165, 187, // 7
       0,   0,   0,   0,   0,   0,   0,   0, // 8
];

#[rustfmt::skip]
const KNIGHT_OPENING_SQUARE_TABLE: [i16; 64] = [
    -105, -21, -58, -33, -17, -28, -19, -23, // 1
     -29, -53, -12,  -3,  -1,  18, -14, -19, // 2
     -23,  -9,  12,  10,  19,  17,  25, -16, // 3
     -13,   4,  16,  13,  28,  19,  21,  -8, // 4
      -9,  17,  19,  53,  37,  69,  18,  22, // 5
     -47,  60,  37,  65,  84, 129,  73,  44, // 6
     -73, -41,  72,  36,  23,  62,   7, -17, // 7
    -167, -89, -34, -49,  61, -97, -15,-107, // 8
];

#[rustfmt::skip]
const KNIGHT_ENDGAME_SQUARE_TABLE: [i16; 64] = [
     -29, -51, -23, -15, -22, -18, -50, -64, // 1
     -42, -20, -10,  -5,  -2, -20, -23, -44, // 2
     -23,  -3,  -1,  15,  10,  -3, -20, -22, // 3
     -18,  -6,  16,  25,  16,  17,   4, -18, // 4
     -17,   3,  22,  22,  22,  11,   8, -18, // 5
     -24, -20,  10,   9,  -1,  -9, -19, -41, // 6
     -25,  -8, -25,  -2,  -9, -25, -24, -52, // 7
     -58, -38, -13, -28, -31, -27, -63, -99, // 8
];

#[rustfmt::skip]
const BISHOP_OPENING_SQUARE_TABLE: [i16; 64] = [
     -33,  -3, -14, -21, -13, -12, -39, -21, // 1
       4,  15,  16,   0,   7,  21,  33,   1, // 2
       0,  15,  15,  15,  14,  27,  18,  10, // 3
      -6,  13,  13,  26,  34,  12,  10,   4, // 4
      -4,   5,  19,  50,  37,  37,   7,  -2, // 5
     -16,  37,  43,  40,  35,  50,  37,  -2, // 6
     -26,  16, -18, -13,  30,  59,  18, -47, // 7
     -29,   4, -82, -37, -25, -42,   7,  -8, // 8
];

#[rustfmt::skip]
const BISHOP_ENDGAME_SQUARE_TABLE: [i16; 64] = [
     -23,  -9, -23,  -5,  -9, -16,  -5, -17, // 1
     -14, -18,  -7,  -1,   4,  -9, -15, -27, // 2
     -12,  -3,   8,  10,  13,   3,  -7, -15, // 3
      -6,   3,  13,  19,   7,  10,  -3,  -9, // 4
      -3,   9,  12,   9,  14,  10,   3,   2, // 5
       2,  -8,   0,  -1,  -2,   6,   0,   4, // 6
      -8,  -4,   7, -12,  -3, -13,  -4, -14, // 7
     -14, -21, -11,  -8,  -7,  -9, -17, -24, // 8
];

#[rustfmt::skip]
const ROOK_OPENING_SQUARE_TABLE: [i16; 64] = [
     -19, -13,   1,  17,  16,   7, -37, -26, // 1
     -44, -16, -20,  -9,  -1,  11,  -6, -71, // 2
     -45, -25, -16, -17,   3,   0,  -5, -33, // 3
     -36, -26, -12,  -1,   9,  -7,   6, -23, // 4
     -24, -11,   7,  26,  24,  35,  -8, -20, // 5
      -5,  19,  26,  36,  17,  45,  61,  16, // 6
      27,  32,  58,  62,  80,  67,  26,  44, // 7
      32,  42,  32,  51,  63,   9,  31,  43, // 8
];

#[rustfmt::skip]
const ROOK_ENDGAME_SQUARE_TABLE: [i16; 64] = [
      -9,   2,   3,  -1,  -5, -13,   4, -20, // 1
      -6,  -6,   0,   2,  -9,  -9, -11,  -3, // 2
      -4,   0,  -5,  -1,  -7, -12,  -8, -16, // 3
       3,   5,   8,   4,  -5,  -6,  -8, -11, // 4
       4,   3,  13,   1,   2,   1,  -1,   2, // 5
       7,   7,   7,   5,   4,  -3,  -5,  -3, // 6
      11,  13,  13,  11,  -3,   3,   8,   3, // 7
      13,  10,  18,  15,  12,  12,   8,   5, // 8
];

#[rustfmt::skip]
const QUEEN_OPENING_SQUARE_TABLE: [i16; 64] = [
      -1, -18,  -9,  10, -15, -25, -31, -50, // 1
     -35,  -8,  11,   2,   8,  15,  -3,   1, // 2
     -14,   2, -11,  -2,  -5,   2,  14,   5, // 3
      -9, -26,  -9, -10,  -2,  -4,   3,  -3, // 4
     -27, -27, -16, -16,  -1,  17,  -2,   1, // 5
     -13, -17,   7,   8,  29,  56,  47,  57, // 6
     -24, -39,  -5,   1, -16,  57,  28,  54, // 7
     -28,   0,  29,  12,  59,  44,  43,  45, // 8
];

#[rustfmt::skip]
const QUEEN_ENDGAME_SQUARE_TABLE: [i16; 64] = [
     -33, -28, -22, -43,  -5, -32, -20, -41, // 1
     -22, -23, -30, -16, -16, -23, -36, -32, // 2
     -16, -27,  15,   6,   9,  17,  10,   5, // 3
     -18,  28,  19,  47,  31,  34,  39,  23, // 4
       3,  22,  24,  45,  57,  40,  57,  36, // 5
     -20,   6,   9,  49,  47,  35,  19,   9, // 6
     -17,  20,  32,  41,  58,  25,  30,   0, // 7
      -9,  22,  22,  27,  27,  19,  10,  20, // 8
];

#[rustfmt::skip]
const KING_OPENING_SQUARE_TABLE: [i16; 64] = [
     -15,  36,  12, -54,   8, -28,  24,  14, // 1
       1,   7,  -8, -64, -43, -16,   9,   8, // 2
     -14, -14, -22, -46, -44, -30, -15, -27, // 3
     -49,  -1, -27, -39, -46, -44, -33, -51, // 4
     -17, -20, -12, -27, -30, -25, -14, -36, // 5
      -9,  24,   2, -16, -20,   6,  22, -22, // 6
      29,  -1, -20,  -7,  -8,  -4, -38, -29, // 7
     -65,  23,  16, -15, -56, -34,   2,  13, // 8
];

#[rustfmt::skip]
const KING_ENDGAME_SQUARE_TABLE: [i16; 64] = [
     -53, -34, -21, -11, -28, -14, -24, -43, // 1
     -27, -11,   4,  13,  14,   4,  -5, -17, // 2
     -19,  -3,  11,  21,  23,  16,   7,  -9, // 3
     -18,  -4,  21,  24,  27,  23,   9, -11, // 4
      -8,  22,  24,  27,  26,  33,  26,   3, // 5
      10,  17,  23,  15,  20,  45,  44,  13, // 6
     -12,  17,  14,  17,  17,  38,  23,  11, // 7
     -74, -35, -18, -18, -11,  15,   4, -17, // 8
];
#[cfg(test)]
mod tests {
    use super::evaluation;
    use crate::board::Board;
    use mattis_types::Eval;

    #[test]
    fn eval_is_color_symmetric() {
        let fens = [
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
            "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1",
            "4k3/1P6/8/8/8/8/8/4K3 w - - 0 1",
            "4k3/8/8/2p5/8/8/6P1/4K3 w - - 0 1",
            "8/1p3k2/8/P7/8/5K2/7p/8 w - - 0 1",
            "r3k3/1pp5/8/8/8/8/PP3P2/R2QK2R w - - 0 1",
            "3rk3/p1q5/8/8/8/8/P1P5/2RQK3 w - - 0 1",
            "4k3/p1p1p3/8/8/8/8/P2P3P/2B1KB2 w - - 0 1",
            "8/5k2/8/3p4/8/2K5/4P3/8 w - - 0 1",
            "rnbqkbnr/ppp1pppp/8/8/3pP3/8/PPPP1PPP/RNBQKBNR b KQkq e3 0 3",
        ];

        for fen in fens {
            let board = Board::from_fen(fen).unwrap();
            let flipped = board.flipped();
            assert_eq!(evaluation(&board), evaluation(&flipped), "{fen} {}", flipped.as_fen());
        }
    }

    #[test]
    fn startpos_is_zero() {
        let board = Board::startpos();
        assert_eq!(evaluation(&board), Eval::DRAW);
    }
}
