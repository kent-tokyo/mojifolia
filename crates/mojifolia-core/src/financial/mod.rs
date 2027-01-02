//! Financial statements: amounts, account names and arithmetic checks.
//!
//! [`read_statement`] takes the rows of a
//! [`forms::Document`](mojifolia_forms::Document). The recognized text is never
//! rewritten, and what does not add up is reported apart from what was read.

mod accounts;
mod check;
mod find;
mod statement;

pub use accounts::concept;
pub use check::{check, check_between, check_trial_balance, Check, CrossCheck, Item};
pub use find::find_statements;
pub use mojifolia_forms::{Status, Suggestion, Value};
pub use statement::{read_statement, Column, Kind, Period, Statement};
