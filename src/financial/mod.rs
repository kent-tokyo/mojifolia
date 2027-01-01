//! Financial statements: amounts, account names and arithmetic checks.
//!
//! This module does not read images or tables. Give it the rows of a
//! statement; it never rewrites the recognized text, and it reports what does
//! not add up separately from what was read.

mod accounts;
mod amount;
mod check;

pub use accounts::concept;
pub use amount::{parse_amount, parse_unit, Amount, Unit, Value};
pub use check::{check, check_trial_balance, Check, Item, Reading, Status, Suggestion};
