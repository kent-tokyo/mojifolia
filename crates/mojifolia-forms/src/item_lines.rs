//! Items listed without a heading row, as on receipts: a name and a price on
//! one line, sometimes with a line such as `2コ × 単150` near it.

use std::collections::BTreeMap;

use crate::{
    narrow, parse_amount, Document, ItemLines, Normalized, Parsed, Piece, Row, Table, TableRow,
    Value, ValueType,
};

/// `2点 × @330`: the count and the price of one, as found in a line.
struct Quantity {
    count: i64,
    unit: String,
    price: i64,
    /// The price was written with a leading zero, a common misreading of `@`.
    doubtful: bool,
    piece: Piece,
    raw: String,
}

fn compact(text: &str) -> String {
    text.chars()
        .map(narrow)
        .filter(|c| !c.is_whitespace())
        .collect()
}

/// Digits with thousands separators at the start of `s`, and what follows.
fn leading_number(s: &str) -> Option<(i64, &str)> {
    let bytes = s.as_bytes();
    let digit = |i: usize| bytes.get(i).is_some_and(u8::is_ascii_digit);
    let mut end = 0;
    while digit(end) {
        end += 1;
    }
    // Groups of three, so that a count right after a price is not taken in.
    while bytes.get(end) == Some(&b',') && (1..=3).all(|n| digit(end + n)) {
        end += 4;
    }
    let digits: String = s[..end].chars().filter(char::is_ascii_digit).collect();
    Some((digits.parse().ok()?, &s[end..]))
}

/// The number ending `s`, and what precedes it.
fn trailing_number(s: &str) -> Option<(i64, &str)> {
    let start = s
        .char_indices()
        .rev()
        .take_while(|(_, c)| c.is_ascii_digit())
        .last()?
        .0;
    Some((s[start..].parse().ok()?, &s[..start]))
}

/// `2点×@¥330` or `単価¥1,300 2枚`.
fn quantity(text: &str, units: &[String]) -> Option<(i64, String, i64, bool)> {
    let s = compact(text);
    let units: Vec<String> = units.iter().map(|u| compact(u)).collect();
    // The price after the sign.
    for (at, sign) in s.match_indices(['×', 'x', 'X', '*']) {
        let (before, after) = (&s[..at], &s[at + sign.len()..]);
        let Some(unit) = units.iter().find(|u| before.ends_with(u.as_str())) else {
            continue;
        };
        let Some((count, _)) = trailing_number(&before[..before.len() - unit.len()]) else {
            continue;
        };
        let after = after.trim_start_matches(['@', '単', '価', '¥']);
        let doubtful = after.starts_with('0') && after.len() > 1;
        if let Some((price, rest)) = leading_number(after) {
            if rest.is_empty() || rest.starts_with(['円', ')']) {
                return Some((count, unit.clone(), price, doubtful));
            }
        }
    }
    // The price of one before the count.
    let after = s
        .split_once("単価")
        .or_else(|| s.split_once("単佰"))
        .map(|(_, a)| a.trim_start_matches([':', '¥', '@']))?;
    // "¥1. 300": a dot for a comma.
    let after = after.replace('.', ",");
    let (price, rest) = leading_number(&after)?;
    let (count, unit) = leading_number(rest)?;
    units
        .iter()
        .find(|u| u.as_str() == unit)
        .map(|u| (count, u.clone(), price, false))
}

/// The price at the end of a row, with the name before it.
struct Priced {
    name: String,
    name_piece: Piece,
    amount: i64,
    raw: String,
    piece: Piece,
    marked: bool,
    /// A count in a column of its own, such as `1点`.
    count: Option<(i64, String, Piece)>,
}

/// `¥1,000` or `300円`, which need no column to be a price.
fn marked(text: &str) -> bool {
    let s = compact(text);
    s.contains('¥') || s.ends_with('円') || s.ends_with("円)")
}

/// `1点` on its own.
fn count(text: &str, units: &[String]) -> Option<(i64, String)> {
    let s = compact(text);
    let (count, unit) = leading_number(&s)?;
    units
        .iter()
        .find(|u| compact(u) == unit)
        .map(|u| (count, u.clone()))
}

/// Notes that may follow a price in a column of their own.
const NOTES: [&str; 6] = ["税込", "税抜", "内税", "外税", "※", "軽"];

fn priced(row: &Row, columns: &[f64], units: &[String]) -> Option<Priced> {
    let mut pieces = &row.pieces[..];
    let mut note = String::new();
    while let Some((last, rest)) = pieces.split_last() {
        if !NOTES.contains(&compact(&last.text).as_str()) {
            break;
        }
        note = last.text.trim().to_owned() + &note;
        pieces = rest;
    }
    let last = pieces.last()?;
    // A mark of the reduced rate may follow the price.
    let (text, mark) = match last.text.trim().strip_suffix(['※', '*', '軽']) {
        Some(t) => (t.trim_end(), true),
        None => (last.text.trim(), false),
    };
    let mut head = &pieces[..pieces.len() - 1];
    let counted = match head.split_last() {
        Some((p, rest)) if !rest.is_empty() => count(&p.text, units).map(|(n, u)| {
            head = rest;
            (n, u, p.clone())
        }),
        _ => None,
    };
    let names = || head.iter().map(|p| p.text.trim());
    let (mut name, name_piece, price) = match parse_amount(text) {
        Parsed::Amount(_) if !head.is_empty() => (
            names().collect::<Vec<_>>().join(" "),
            head[0].clone(),
            text.to_owned(),
        ),
        Parsed::Amount(_) => return None,
        // The name and the price were recognized as one line.
        _ => {
            let at = text.rfind(['¥', '￥'])?;
            let name = text[..at].trim_end();
            let all: Vec<&str> = names().chain([name]).collect();
            (all.join(" "), pieces[0].clone(), text[at..].to_owned())
        }
    };
    let Parsed::Amount(amount) = parse_amount(&price) else {
        return None;
    };
    // A number of a slip or a terminal is not a price: without a currency
    // sign it must stand in the column of the prices.
    let aligned = columns
        .iter()
        .any(|&x| (x - last.rect.right).abs() < 1.5 * last.rect.height());
    if !(marked(&price) || aligned) || !name.chars().any(char::is_alphabetic) {
        return None;
    }
    // "コーラ 1点" read as one line.
    let mut counted = counted;
    if counted.is_none() {
        if let Some(stem) = name.trim_end().strip_suffix('点') {
            let stem = stem.trim_end();
            let digits = stem
                .chars()
                .rev()
                .take_while(|c| narrow(*c).is_ascii_digit());
            let at = stem.len() - digits.map(char::len_utf8).sum::<usize>();
            let number: String = stem[at..].chars().map(narrow).collect();
            let before = &stem[..at];
            if let (Ok(n), true) = (number.parse(), before.ends_with([' ', '※'])) {
                counted = Some((n, "点".to_owned(), name_piece.clone()));
                name = before.trim_end().to_owned();
            }
        }
    }
    // "税込" on an item says how its price is stated.
    if note.contains("税込") {
        name.push_str("（税込）");
    }
    Some(Priced {
        name,
        name_piece,
        amount,
        raw: price,
        piece: last.clone(),
        marked: mark || note.contains('※') || note.contains('軽'),
        count: counted,
    })
}

fn value(piece: &Piece, raw: &str, parsed: Parsed) -> Value {
    let mut value = Value::from_piece(piece, raw, ValueType::Text);
    value.parsed = parsed;
    if value.raw != piece.text.trim() {
        // The other readings are of the whole line.
        value.alternatives.clear();
    }
    value
}

fn attach(row: &mut TableRow, q: &Quantity) {
    let amount = row.cells.get("amount").and_then(Value::amount);
    let fits = q.count.checked_mul(q.price) == amount.map(|a| a.abs());
    let count = Parsed::Decimal {
        digits: q.count,
        scale: 0,
    };
    row.cells
        .insert("quantity".into(), value(&q.piece, &q.raw, count));
    row.cells.insert(
        "unit".into(),
        value(&q.piece, &q.unit, Parsed::Text(q.unit.clone())),
    );
    // A doubtful price is kept only if the arithmetic confirms it.
    if fits || !q.doubtful {
        row.cells.insert(
            "unit_price".into(),
            value(&q.piece, &q.raw, Parsed::Amount(q.price)),
        );
    }
}

fn says(text: &Normalized, words: &[String]) -> bool {
    words.iter().any(|w| text.contains(w))
}

pub(crate) fn item_lines(spec: &ItemLines, document: &Document) -> Table {
    let columns: Vec<f64> = document
        .pieces()
        .filter(|p| marked(&p.text))
        .map(|p| p.rect.right)
        .collect();
    let mut rows: Vec<TableRow> = Vec::new();
    // A quantity waiting for its item, and a name waiting for its price.
    let mut pending: Option<Quantity> = None;
    let mut name: Option<(u32, f64, String, Piece)> = None;
    for row in document.rows() {
        let text = row.text();
        let normalized = Normalized::new(&text);
        if says(&normalized, &spec.end) {
            // A total printed above the items does not end them.
            if rows.is_empty() {
                (pending, name) = (None, None);
                continue;
            }
            break;
        }
        if says(&normalized, &spec.skip) {
            continue;
        }
        let found = row.pieces.iter().enumerate().find_map(|(i, piece)| {
            // The expression may be one line or several side by side.
            let joined: Vec<&str> = row.pieces[i..].iter().map(|p| p.text.as_str()).collect();
            let (n, raw) = match quantity(&piece.text, &spec.units) {
                Some(n) => (n, piece.text.clone()),
                None => (quantity(&joined.join(" "), &spec.units)?, joined.join(" ")),
            };
            Some((
                Quantity {
                    count: n.0,
                    unit: n.1,
                    price: n.2,
                    doubtful: n.3,
                    piece: piece.clone(),
                    raw,
                },
                i,
            ))
        });
        let item = match &found {
            None => priced(row, &columns, &spec.units),
            // "2コ×単150  ¥300" under the name of the item.
            Some((q, i)) => {
                let after = row.pieces.len() > i + 1
                    && row
                        .pieces
                        .last()
                        .is_some_and(|p| matches!(parse_amount(&p.text), Parsed::Amount(a) if a == q.count * q.price));
                match (&name, after.then(|| row.pieces.last()).flatten()) {
                    (Some((page, _, n, piece)), Some(price)) if *page == row.page => Some(Priced {
                        name: n.clone(),
                        name_piece: piece.clone(),
                        amount: q.count * q.price,
                        raw: price.text.clone(),
                        piece: price.clone(),
                        marked: false,
                        count: None,
                    }),
                    _ => None,
                }
            }
        };
        if let Some((q, _)) = found {
            match (item, rows.last_mut()) {
                (Some(item), _) => {
                    rows.push(table_row(spec, row, item));
                    if let Some(last) = rows.last_mut() {
                        attach(last, &q);
                    }
                }
                (None, Some(last))
                    if last.cells.get("amount").and_then(Value::amount)
                        == q.count.checked_mul(q.price)
                        && !last.cells.contains_key("quantity") =>
                {
                    attach(last, &q)
                }
                (None, _) => pending = Some(q),
            }
            name = None;
            continue;
        }
        match item {
            Some(item) => {
                rows.push(table_row(spec, row, item));
                if let (Some(q), Some(last)) = (pending.take(), rows.last_mut()) {
                    attach(last, &q);
                }
                name = None;
            }
            None => {
                name = row
                    .pieces
                    .first()
                    .filter(|_| text.chars().any(char::is_alphabetic))
                    .map(|p| (row.page, row.top(), text.clone(), p.clone()));
            }
        }
    }
    Table {
        id: spec.id.clone(),
        unit: None,
        rows,
    }
}

fn table_row(spec: &ItemLines, row: &Row, item: Priced) -> TableRow {
    let discount = says(&Normalized::new(&item.name), &spec.discount);
    let amount = if discount {
        -item.amount.abs()
    } else {
        item.amount
    };
    let mut name = item.name;
    if item.marked {
        name.push('※');
    }
    let mut cells = BTreeMap::new();
    let description = value(&item.name_piece, &name, Parsed::Text(name.clone()));
    cells.insert("description".to_owned(), description);
    cells.insert(
        "amount".to_owned(),
        value(&item.piece, &item.raw, Parsed::Amount(amount)),
    );
    if let Some((n, unit, piece)) = item.count {
        let parsed = Parsed::Decimal {
            digits: n,
            scale: 0,
        };
        cells.insert("quantity".to_owned(), value(&piece, &piece.text, parsed));
        cells.insert(
            "unit".to_owned(),
            value(&piece, &unit, Parsed::Text(unit.clone())),
        );
    }
    TableRow {
        cells,
        page: row.page,
        left: row.pieces.first().map_or(0.0, |p| p.rect.left),
        top: row.top(),
    }
}

#[cfg(test)]
mod tests {
    use super::quantity;

    #[test]
    fn quantity_lines() {
        let units: Vec<String> = ["点", "コ", "枚"].map(String::from).to_vec();
        let read = |s: &str| quantity(s, &units).map(|q| (q.0, q.2, q.3));
        assert_eq!(read("2点×@¥480"), Some((2, 480, false)));
        assert_eq!(read("（２コ × 単150）"), Some((2, 150, false)));
        assert_eq!(read("2点× 0330"), Some((2, 330, true)));
        assert_eq!(read("単価 ¥1. 300 2 枚"), Some((2, 1300, false)));
        assert_eq!(read("B5 × 10"), None);
    }
}
