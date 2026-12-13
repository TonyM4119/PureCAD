// SPDX-License-Identifier: MIT
//! Manual G-code on a mill (MitCad PT4, adapted from MitCad's
//! `core/cam/src/turning`): blocks of the user's own lines written between
//! operations, such as a stop to move a clamp or turn the part over, a
//! probing macro, or a pallet or air-blast code. The post writes each
//! before its place with the spindle and the coolant off and the tool up at
//! the safe height, fenced by [`MANUAL_BEGIN`] and [`MANUAL_END`] comments
//! (written even when comments are off); after it the header's modes and
//! the work offset again, and the next operation from its tool change.
//! Neither the simulation nor the read-back sees their moves.

use serde::{Deserialize, Serialize};

pub use crate::turning::check::Control;

/// A block of manual G-code, written before the operation `at` (after the
/// last when `at` is the operations' count).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ManualBlock {
    /// Its name, written in the comment that opens it.
    pub name: String,
    pub at: usize,
    /// Its lines, each written as it is (blank lines left out).
    pub lines: Vec<String>,
}

/// The comment that opens a manual block in the written program (its
/// start: the block's name follows).
pub const MANUAL_BEGIN: &str = "MANUAL CODE BEGIN";
/// The comment that closes a manual block.
pub const MANUAL_END: &str = "MANUAL CODE END";

/// What a manual block's line holds that the control would not run as a
/// part of the program (mitcad#2506), in words; none when the post may
/// write it as it is. Refused: a character other than printable ASCII
/// (a tab too), the fencing comments' text, a comment that is not closed,
/// a tape mark (`%`), an N word (the post numbers the lines and the
/// cycles refer to them), the program's end (M2, M30) and, on a Fanuc
/// control, an O word (a program number), M99 (a return or a jump) and
/// lower case letters outside comments; on LinuxCNC an O word other than a
/// subroutine call (`o<name> call`). Runs of letters (a macro's `GOTO`,
/// `SIN`, `EQ`) are words of their own, not addresses; `;` starts a
/// comment on LinuxCNC.
pub fn manual_refusal(line: &str, control: Control) -> Option<String> {
    let lcnc = control == Control::LinuxCnc;
    if line.chars().any(|c| !c.is_ascii() || c.is_ascii_control()) {
        return Some("a character the control does not read here (only printable ASCII, no tabs)".to_owned());
    }
    let upper = line.to_ascii_uppercase();
    if upper.contains(MANUAL_BEGIN) || upper.contains(MANUAL_END) {
        return Some("the text of the comments that fence the manual code".to_owned());
    }
    // The code outside comments.
    let mut code = String::new();
    let mut comment = false;
    for c in line.chars() {
        if comment {
            if c == ')' {
                comment = false;
            }
            continue;
        }
        match c {
            '(' => comment = true,
            ';' if lcnc => break,
            c => code.push(c),
        }
    }
    if comment {
        return Some("a comment that is not closed".to_owned());
    }
    if code.contains('%') {
        return Some("a tape mark (%), which ends the program there".to_owned());
    }
    if !lcnc && code.chars().any(|c| c.is_ascii_lowercase()) {
        return Some("lower case letters: the control reads capitals".to_owned());
    }
    let chars: Vec<char> = code.to_ascii_uppercase().chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if !chars[i].is_ascii_alphabetic() {
            i += 1;
            continue;
        }
        let start = i;
        while i < chars.len() && chars[i].is_ascii_alphabetic() {
            i += 1;
        }
        if i - start > 1 {
            continue;
        }
        let letter = chars[start];
        let mut j = i;
        while j < chars.len() && chars[j] == ' ' {
            j += 1;
        }
        let mut value = String::new();
        while j < chars.len() && (chars[j].is_ascii_digit() || matches!(chars[j], '.' | '-' | '+')) {
            value.push(chars[j]);
            j += 1;
        }
        match letter {
            'N' => {
                return Some("an N word: the post numbers the lines itself, and its cycles refer to them".to_owned());
            }
            'O' if !lcnc => {
                return Some("an O word, a program number inside the program".to_owned());
            }
            'O' => {
                let rest: String = chars[j..].iter().collect();
                let call = rest.split(|c: char| !c.is_ascii_alphabetic()).any(|w| w == "CALL");
                if !call {
                    return Some("an O word other than a subroutine call (o<name> call)".to_owned());
                }
                // The rest is the call's name and arguments.
                return None;
            }
            'M' => match value.parse::<u32>() {
                Ok(v @ (2 | 30)) => {
                    return Some(format!("M{v}, the program's end; the post writes the end after the operations"));
                }
                Ok(99) if !lcnc => {
                    return Some("M99, a return or a jump that leaves the program's order".to_owned());
                }
                _ => {}
            },
            _ => {}
        }
        i = j.max(i);
    }
    None
}
