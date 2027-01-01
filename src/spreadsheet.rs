//! Reading and writing CSV files, and the many ways other tools write dates and numbers in them.

use chrono::NaiveDate;
use serde_json::Value;

/// Marks a file as UTF-8. Without it, Excel shows é and £ wrongly.
const UTF8_MARK: &str = "\u{feff}";

// Writing

/// Makes a CSV file that Excel opens properly. Each column is a heading and the field it holds.
pub fn write(columns: &[(&str, &str)], rows: &[Value]) -> Vec<u8> {
    let mut writer = csv::WriterBuilder::new().terminator(csv::Terminator::CRLF).from_writer(UTF8_MARK.into());
    let headings = columns.iter().map(|(heading, _)| (*heading).to_owned()).collect();
    let cells = rows.iter().map(|row| columns.iter().map(|(_, field)| cell(&row[*field])).collect());
    for record in std::iter::once(headings).chain(cells) {
        let record: Vec<String> = record;
        writer.write_record(record).expect("writing to memory works, and every row has the same length");
    }
    writer.into_inner().expect("writing to memory works")
}

fn cell(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => guard(text),
        // Sums such as 0.1 + 0.2 would otherwise show their rounding errors.
        Value::Number(number) => {
            number.as_f64().map_or(String::new(), |number| ((number * 1e6).round() / 1e6).to_string())
        }
        other => other.to_string(),
    }
}

pub fn round(number: f64) -> f64 {
    (number * 100.0).round() / 100.0
}

/// True for text that Excel would run as a formula, even behind apostrophes that we added.
fn is_like_formula(text: &str) -> bool {
    text.trim_start_matches('\'').starts_with(['=', '+', '-', '@', '\t', '\r'])
}

/// Puts an apostrophe before anything Excel would run as a formula, so a title can't do harm.
fn guard(text: &str) -> String {
    if is_like_formula(text) { format!("'{text}") } else { text.to_owned() }
}

/// Takes off the apostrophe that `guard` adds.
fn unguard(text: &str) -> &str {
    match text.strip_prefix('\'') {
        Some(rest) if is_like_formula(rest) => rest,
        _ => text,
    }
}

// Reading

/// Reads every row, headings first. Rows can have different lengths.
pub fn read(text: &str) -> Result<Vec<Vec<String>>, csv::Error> {
    let text = text.trim_start_matches(UTF8_MARK);
    // Excel writes and reads a first line such as "sep=;" to say what is between the cells.
    let (separator, text) = match text.strip_prefix("sep=").and_then(|rest| rest.split_once('\n')) {
        Some((separator, rest)) => (separator.bytes().next().unwrap_or(b','), rest),
        None => (find_separator(text), text),
    };
    csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .delimiter(separator)
        .from_reader(text.as_bytes())
        .records()
        .map(|record| Ok(record?.iter().map(|cell| unguard(cell.trim()).to_owned()).collect()))
        .collect()
}

/// Excel uses semicolons where decimals have commas, and tabs in its "Unicode text" files.
fn find_separator(text: &str) -> u8 {
    let mut is_quoted = false;
    let mut counts = [(b',', 0), (b';', 0), (b'\t', 0)];
    for byte in text.bytes() {
        match byte {
            b'"' => is_quoted = !is_quoted,
            b'\n' if !is_quoted => break,
            _ if !is_quoted => counts.iter_mut().filter(|(mark, _)| *mark == byte).for_each(|(_, count)| *count += 1),
            _ => {}
        }
    }
    // The first of the highest, so that a file with one column counts as having commas.
    counts.into_iter().rev().max_by_key(|(_, count)| *count).map_or(b',', |(mark, _)| mark)
}

/// Reads a number such as 7.5, 7,5, 1,250 or "8 hours".
pub fn parse_number(text: &str) -> Option<f64> {
    let lower = text.to_lowercase();
    let text = ["hours", "hour", "hrs", "hr", "h"].iter().find_map(|unit| lower.strip_suffix(unit)).unwrap_or(&lower);
    let mut text: String = text.chars().filter(|letter| !letter.is_whitespace()).collect();
    match text.rsplit_once(',') {
        // A comma with three figures after it splits up thousands. Otherwise it starts the decimals.
        Some((whole, rest)) if !rest.contains('.') && rest.len() != 3 && !whole.contains(',') => {
            text = text.replace(',', ".");
        }
        _ => text.retain(|letter| letter != ','),
    }
    text.parse().ok().filter(|number: &f64| number.is_finite())
}

/// What the numbers in a date such as 03/04/2027 say about its order.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum DateOrder {
    DayFirst,
    MonthFirst,
    Unclear,
}

/// Says which order a date is in, or nothing if it is written in a way that leaves no doubt.
pub fn date_order(text: &str) -> Option<DateOrder> {
    let parts = date_parts(text)?;
    let (first, second): (u32, u32) = (parts[0].parse().ok()?, parts[1].parse().ok()?);
    match (first, second) {
        _ if parts[0].len() == 4 => None,
        (13.., _) => Some(DateOrder::DayFirst),
        (_, 13..) => Some(DateOrder::MonthFirst),
        _ => Some(DateOrder::Unclear),
    }
}

/// Reads a date with or without a time after it, such as 2027-01-31, 31/01/2027, 31/Jan/27 or Jan 31, 2027.
pub fn parse_date(text: &str, is_day_first: bool) -> Option<NaiveDate> {
    let parts = date_parts(text)?;
    let [first, second, third] = parts.each_ref().map(String::as_str);
    let (day, month, year) = if first.len() == 4 {
        (third, second, first)
    } else if month_number(first).is_some() {
        (second, first, third)
    } else if month_number(second).is_some() || is_day_first {
        (first, second, third)
    } else {
        (second, first, third)
    };
    let month = month_number(month).or_else(|| month.parse().ok())?;
    let year: i32 = match year.len() {
        2 => 2000 + year.parse::<i32>().ok()?,
        4 => year.parse().ok()?,
        _ => return None,
    };
    NaiveDate::from_ymd_opt(year, month, day.parse().ok()?)
}

/// The three parts of a date, if nothing but a time follows them.
fn date_parts(text: &str) -> Option<[String; 3]> {
    // The T in 2027-01-31T09:30:00 comes between the date and the time.
    let text = if text.as_bytes().get(10) == Some(&b'T') { text.replacen('T', " ", 1) } else { text.to_owned() };
    let mut parts = text.split(['/', '-', '.', ' ', ',']).filter(|part| !part.is_empty());
    let date = [parts.next()?, parts.next()?, parts.next()?].map(str::to_owned);
    let is_time = parts.next().is_none_or(|time| time.contains(':'));
    (is_time && date.iter().all(|part| part.is_ascii())).then_some(date)
}

fn month_number(name: &str) -> Option<u32> {
    const MONTHS: [&str; 12] = [
        "january",
        "february",
        "march",
        "april",
        "may",
        "june",
        "july",
        "august",
        "september",
        "october",
        "november",
        "december",
    ];
    let name = name.to_lowercase();
    let found = MONTHS.iter().position(|month| name.len() >= 3 && month.starts_with(&name))?;
    Some(found as u32 + 1)
}

/// Turns the HTML that Azure DevOps keeps descriptions in into Markdown. Anything unusual becomes plain text.
pub fn from_html(html: &str) -> String {
    let mut text = String::new();
    let mut rest = html;
    while let Some(start) = rest.find('<') {
        text.push_str(&rest[..start]);
        rest = &rest[start..];
        let Some(end) = rest.find('>') else { break };
        let tag = rest[1..end].to_lowercase();
        let name = tag.split([' ', '/']).find(|part| !part.is_empty()).unwrap_or_default();
        match (name, tag.starts_with('/')) {
            ("br" | "tr", _) | ("div" | "ul" | "ol", true) => text.push('\n'),
            ("p" | "h1" | "h2" | "h3" | "h4" | "table", _) => text.push_str("\n\n"),
            ("li", false) => text.push_str("\n- "),
            ("td" | "th", true) => text.push(' '),
            ("div", false) if !text.is_empty() && !text.ends_with('\n') => text.push('\n'),
            _ => {}
        }
        rest = &rest[end + 1..];
    }
    text.push_str(rest);
    let named = [("&nbsp;", " "), ("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&#39;", "'"), ("&amp;", "&")];
    for (code, letter) in named {
        text = text.replace(code, letter);
    }
    let mut lines: Vec<&str> = text.lines().map(str::trim).collect();
    lines.dedup_by(|next, line| next.is_empty() && line.is_empty());
    lines.join("\n").trim().to_owned()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn what_is_written_reads_back_the_same() {
        let awkward = ["=1+1", "'=1+1", "-5", "'quoted'", "a, \"b\"\nc", "£é", "- a list\n- of two", ""];
        let rows: Vec<Value> = awkward.iter().map(|text| json!({ "text": text, "sum": 0.1 + 0.2 })).collect();
        let file = String::from_utf8(write(&[("Text", "text"), ("Sum", "sum")], &rows)).unwrap();
        assert!(file.starts_with("\u{feff}Text,Sum\r\n'=1+1,0.3\r\n"), "{file}");
        let found: Vec<String> = read(&file).unwrap().into_iter().skip(1).map(|row| row[0].clone()).collect();
        assert_eq!(found, awkward);
    }

    #[test]
    fn separators_are_recognised() {
        for file in ["a,b;c\n1,2", "a;\"b,,,,c\"\n1;2", "a\tb\n1\t2", "sep=;\r\na;b,c,d\n1;2"] {
            let rows = read(file).unwrap();
            assert_eq!((rows[0].len(), rows[1].len()), (2, 2), "{file}");
        }
        assert_eq!(read("Title\nOne").unwrap(), [["Title"], ["One"]]);
    }

    #[test]
    fn numbers_are_read_as_people_write_them() {
        let numbers =
            [("7.5", 7.5), ("7,5", 7.5), ("1,250", 1250.0), ("1,250.5", 1250.5), ("8 hours", 8.0), ("2h", 2.0)];
        for (text, number) in numbers {
            assert_eq!(parse_number(text), Some(number), "{text}");
        }
        for text in ["", "lots", "2 days", "nan", "inf"] {
            assert_eq!(parse_number(text), None, "{text}");
        }
    }

    #[test]
    fn dates_are_read_as_other_tools_write_them() {
        let day = NaiveDate::from_ymd_opt(2027, 1, 31);
        for text in [
            "2027-01-31",
            "2027-01-31T09:30:00Z",
            "2027-01-31 09:30",
            "31/01/2027",
            "31.1.2027 09:30:00",
            "31/Jan/27 12:00 AM",
            "31 January 2027",
            "31-JAN-27",
            "Jan 31, 2027",
            "2027/1/31",
        ] {
            assert_eq!(parse_date(text, true), day, "{text}");
        }
        assert_eq!(parse_date("1/31/2027 12:00:00 AM", false), day);
        for text in ["soon", "31/13/2027", "30/02/2027", "31/01/2027 or so", "1/2/3", "ma 1 2027", "é/é/2027"] {
            assert_eq!(parse_date(text, true), None, "{text}");
        }
        assert_eq!(parse_date("3 Sept 2027", true), NaiveDate::from_ymd_opt(2027, 9, 3));
        assert_eq!(date_order("31/01/2027"), Some(DateOrder::DayFirst));
        assert_eq!(date_order("1/31/2027"), Some(DateOrder::MonthFirst));
        assert_eq!(date_order("3/4/2027"), Some(DateOrder::Unclear));
        assert_eq!((date_order("2027-03-04"), date_order("3/Apr/27")), (None, None));
    }

    #[test]
    fn html_becomes_readable() {
        let html =
            "<div>Fit the <b>rack</b>:</div><ul><li>Rails</li><li>Shelf &amp; bolts</li></ul><p>a &lt; b&nbsp;</p>";
        assert_eq!(from_html(html), "Fit the rack:\n\n- Rails\n- Shelf & bolts\n\na < b");
        assert_eq!(from_html("1 < 2"), "1 < 2");
    }
}
