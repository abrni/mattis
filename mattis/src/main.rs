use std::{
    io::{BufRead, BufReader},
    path::PathBuf,
};

use clap::{Parser, Subcommand};
use mattis::{
    board::{Board, FenError},
    notation::SmithNotation,
    perft::perft_full,
    search::{
        lazy_smp::{LazySMPSetup, SearchConfig},
        ReportMode,
    },
};
use mattis_uci::{self as uci, EngineMessage, GuiMessage, Id};

use crate::SetupPosError::IllegalMove;

const DEFAULT_THREADS: usize = 12;
const MAX_THREADS: usize = 256;
const FEN_STARTPOS: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

#[derive(Debug, Parser, Clone)]
struct Args {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Debug, Default, Subcommand, Clone)]
enum Command {
    /// Starts the engine in UCI mode. (Default)
    #[default]
    Uci,

    /// Runs a perft testsuite.
    Perft {
        /// Skip tests with this many or more expected leaf nodes.
        #[arg(long, short)]
        skip: Option<u32>,
        /// Read testcases from a file. Otherwise a default builtin testsuite is used.
        #[arg(long, short)]
        file: Option<PathBuf>,
    },

    /// Runs a single search.
    Search {
        /// Start position in FEN format.
        #[arg(long, short, default_value_t = FEN_STARTPOS.to_string())]
        startpos: String,

        /// Disable null pruning
        #[arg(long)]
        no_null_pruning: bool,
    },
}

fn main() {
    let args = Args::parse();
    let command = args.command.unwrap_or(Command::Uci); // Default to UCI, if no command is given

    match command {
        Command::Uci => uci_loop(),
        Command::Perft { file, skip } => perft_full(file.as_deref(), skip),
        Command::Search {
            startpos,
            no_null_pruning,
        } => single_search(&startpos, !no_null_pruning),
    }
}

fn single_search(pos: &str, null_pruning: bool) {
    let go = uci::Go {
        depth: Some(13),
        ..Default::default()
    };

    let search_config = SearchConfig {
        report_mode: ReportMode::Full,
        allow_null_pruning: null_pruning,
        go,
    };
    let config = search_config;

    let mut lazysmp = LazySMPSetup::default().create();
    let board = Board::from_fen(pos).unwrap();
    lazysmp.start_search(board, config).unwrap();
    while lazysmp.is_search_running() {}
}

fn uci_loop() {
    let mut board = Board::from_fen(FEN_STARTPOS).unwrap();
    let mut lazysmp = LazySMPSetup::default().create();

    let mut stdin = BufReader::new(std::io::stdin());
    let mut input = String::new();

    loop {
        input.clear();

        match stdin.read_line(&mut input) {
            Ok(0) => break,
            Ok(_) => (),
            Err(e) => {
                eprintln!("can't read from stdin: {e}");
                break;
            }
        }

        let Ok(message) = GuiMessage::parse(&input) else {
            eprintln!("Received unknown command");
            continue;
        };

        match message {
            GuiMessage::Uci => print_uci_info(),
            GuiMessage::Ucinewgame => {
                board = Board::from_fen(FEN_STARTPOS).unwrap();
                lazysmp.stop_search();
                lazysmp.wait_until_idle();
                lazysmp.reset_ttable();
            }
            GuiMessage::Isready => println!("{}", EngineMessage::Readyok),
            GuiMessage::Position { pos, moves } => match setup_position(pos, &moves) {
                Ok(new_board) => {
                    board = new_board;
                }
                Err(e) => eprintln!("invalid position: {e}"),
            },
            GuiMessage::Go(go) => {
                let config = SearchConfig {
                    report_mode: ReportMode::Uci,
                    allow_null_pruning: true,
                    go,
                };

                if lazysmp.start_search(board.clone(), config).is_err() {
                    eprintln!("Already searching");
                };
            }
            GuiMessage::Stop => {
                lazysmp.stop_search();
            }
            GuiMessage::Setoption { name, value } => {
                if !name.eq_ignore_ascii_case("Threads") {
                    eprintln!("unknown option: {name}");
                    continue;
                }

                match value.as_deref().map(str::parse::<usize>) {
                    Some(Ok(threads @ 1..=MAX_THREADS)) => {
                        lazysmp.stop_search();
                        lazysmp = LazySMPSetup::default().thread_count(threads).create();
                    }
                    _ => eprintln!("invalid value for Threads: {value:?}"),
                }
            }
            GuiMessage::Quit => break,
            _ => eprintln!("This uci command is currently not supported."),
        }
    }

    lazysmp.stop_search();
}

fn print_uci_info() {
    let name_msg: EngineMessage = EngineMessage::Id(Id::Name("Mattis".to_string()));
    let author_msg: EngineMessage = EngineMessage::Id(Id::Author("Anton Bornhoeft".to_string()));

    println!("{name_msg}",);
    println!("{author_msg}");
    println!("option name Threads type spin default {DEFAULT_THREADS} min 1 max {MAX_THREADS}");
    println!("{}", EngineMessage::Uciok);
}

#[derive(Debug, thiserror::Error)]
enum SetupPosError {
    #[error("invalid fen: {0}")]
    InvalidFen(#[from] FenError),
    #[error("illegal move: {0}")]
    IllegalMove(String),
}

fn setup_position(pos: uci::Position, moves: &[String]) -> Result<Board, SetupPosError> {
    let fen = match &pos {
        uci::Position::Fen(fen) => fen,
        uci::Position::Startpos => FEN_STARTPOS,
    };

    let mut board = Board::from_fen(fen)?;

    for move_str in moves {
        let chess_move = board
            .find_move::<SmithNotation>(move_str)
            .ok_or_else(|| IllegalMove(move_str.clone()))?;

        board.make_move(chess_move);
    }

    board.ply = 0;
    Ok(board)
}
