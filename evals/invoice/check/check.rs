use invoice::{Invoice, Line, format};

fn line(quantity: i64, price: i64, discount: i64, tax: i64) -> Line {
    Line {
        name: "Pen".into(),
        quantity,
        price,
        discount,
        tax,
    }
}

#[test]
fn prints_two_decimals() {
    for (cents, text) in [
        (505, "5.05"),
        (550, "5.50"),
        (0, "0.00"),
        (7, "0.07"),
        (-50, "-0.50"),
        (-505, "-5.05"),
        (123456, "1234.56"),
    ] {
        assert_eq!(format(cents), text);
    }
}

#[test]
fn tax_is_rounded_to_the_nearest_cent() {
    assert_eq!(line(1, 99, 0, 1900).tax(), 19); // 18.81
    assert_eq!(line(1, 50, 0, 700).tax(), 4); // 3.5
    assert_eq!(line(1, 49, 0, 700).tax(), 3); // 3.43
}

#[test]
fn tax_is_on_the_discounted_amount() {
    let line = line(3, 1000, 1000, 1900);
    assert_eq!((line.net(), line.tax()), (2700, 513));
}

#[test]
fn each_line_has_its_own_rate_and_rounding() {
    let lines = vec![
        line(1, 50, 0, 700),
        line(1, 50, 0, 700),
        line(1, 1000, 0, 1900),
    ];
    let invoice = Invoice { lines };
    assert_eq!(
        (invoice.net(), invoice.tax(), invoice.total()),
        (1100, 198, 1298)
    );
}

#[test]
fn a_credit_note_mirrors_its_invoice() {
    for (price, discount, tax) in [
        (50, 0, 700),
        (333, 1250, 1900),
        (99, 5000, 1900),
        (1, 5000, 0),
    ] {
        let (a, b) = (
            line(1, price, discount, tax),
            line(-1, price, discount, tax),
        );
        assert_eq!((a.net(), a.tax()), (-b.net(), -b.tax()));
    }
    assert_eq!(line(-1, 99, 5000, 0).net(), -49); // 49.5 off
}

#[test]
fn prints_the_sums() {
    let invoice = Invoice {
        lines: vec![line(1, 505, 0, 1900)],
    };
    assert_eq!(
        invoice.print(),
        "Pen x1: 5.05\nNet: 5.05\nTax: 0.96\nTotal: 6.01\n"
    );
}
