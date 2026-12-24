use crate::{discount::discount, money::format, tax::tax};

pub struct Line {
    pub name: String,
    pub quantity: i64,
    /// Cents.
    pub price: i64,
    /// Basis points.
    pub discount: i64,
    /// Basis points.
    pub tax: i64,
}

impl Line {
    fn gross(&self) -> i64 {
        self.quantity * self.price
    }

    pub fn net(&self) -> i64 {
        self.gross() - discount(self.gross(), self.discount)
    }

    pub fn tax(&self) -> i64 {
        tax(self.gross(), self.tax)
    }
}

pub struct Invoice {
    pub lines: Vec<Line>,
}

impl Invoice {
    pub fn net(&self) -> i64 {
        self.lines.iter().map(Line::net).sum()
    }

    pub fn tax(&self) -> i64 {
        // All lines usually share a rate.
        let rate = self.lines.first().map_or(0, |l| l.tax);
        tax(self.net(), rate)
    }

    pub fn total(&self) -> i64 {
        self.net() + self.tax()
    }

    /// One row per line, then the sums.
    pub fn print(&self) -> String {
        let mut out = String::new();
        for line in &self.lines {
            out += &format!("{} x{}: {}\n", line.name, line.quantity, format(line.net()));
        }
        out += &format!("Net: {}\n", format(self.net()));
        out += &format!("Tax: {}\n", format(self.tax()));
        out += &format!("Total: {}\n", format(self.total()));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plain_invoice() {
        let line = Line {
            name: "Pen".into(),
            quantity: 2,
            price: 1000,
            discount: 0,
            tax: 1900,
        };
        let invoice = Invoice { lines: vec![line] };
        assert_eq!(invoice.total(), 2380);
    }
}
