//! Tables that print as aligned markdown and also save as JSON.

use std::fmt::Write;

pub enum Value {
    Text(String),
    /// The number and how many decimals to print. JSON keeps full precision.
    Number(f64, usize),
}

impl Value {
    fn shown(&self) -> String {
        match self {
            Value::Text(text) => text.clone(),
            Value::Number(n, _) if n.is_nan() => "-".into(),
            Value::Number(n, decimals) => format!("{n:.decimals$}"),
        }
    }

    fn json(&self) -> String {
        match self {
            Value::Text(text) => quote(text),
            Value::Number(n, _) if n.is_finite() => n.to_string(),
            Value::Number(..) => "null".into(),
        }
    }
}

pub struct Table {
    pub key: &'static str,
    /// Heading and JSON key of each column.
    pub columns: Vec<(&'static str, &'static str)>,
    pub rows: Vec<Vec<Value>>,
}

impl Table {
    pub fn markdown(&self) -> String {
        let cells: Vec<Vec<String>> = self
            .rows
            .iter()
            .map(|row| row.iter().map(Value::shown).collect())
            .collect();
        let is_text = |c: usize| matches!(self.rows.first().map(|r| &r[c]), Some(Value::Text(_)));
        let widths: Vec<usize> = (0..self.columns.len())
            .map(|c| {
                let widest = cells
                    .iter()
                    .map(|row| row[c].chars().count())
                    .max()
                    .unwrap_or(0);
                widest.max(self.columns[c].0.chars().count())
            })
            .collect();

        let mut out = String::new();
        let mut line = |row: Vec<&str>| {
            for (c, cell) in row.iter().enumerate() {
                let width = widths[c];
                let _ = if is_text(c) {
                    write!(out, "| {cell:<width$} ")
                } else {
                    write!(out, "| {cell:>width$} ")
                };
            }
            out.push_str("|\n");
        };
        line(self.columns.iter().map(|(heading, _)| *heading).collect());
        let rules: Vec<String> = (0..widths.len())
            .map(|c| {
                let dashes = "-".repeat(widths[c] - 1);
                if is_text(c) {
                    format!("{dashes}-")
                } else {
                    format!("{dashes}:")
                }
            })
            .collect();
        line(rules.iter().map(String::as_str).collect());
        for row in &cells {
            line(row.iter().map(String::as_str).collect());
        }
        out
    }

    fn json(&self) -> String {
        let rows: Vec<String> = self
            .rows
            .iter()
            .map(|row| {
                let fields: Vec<String> = self
                    .columns
                    .iter()
                    .zip(row)
                    .map(|((_, key), value)| format!("{}: {}", quote(key), value.json()))
                    .collect();
                format!("    {{{}}}", fields.join(", "))
            })
            .collect();
        format!("  {}: [\n{}\n  ]", quote(self.key), rows.join(",\n"))
    }
}

pub fn json(settings: &[(&str, u64)], tables: &[Table]) -> String {
    let settings = settings
        .iter()
        .map(|(key, n)| format!("  {}: {n}", quote(key)));
    let parts: Vec<String> = settings.chain(tables.iter().map(Table::json)).collect();
    format!("{{\n{}\n}}\n", parts.join(",\n"))
}

fn quote(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}
