use pebble::run;

fn prints(source: &str, output: &str) {
    let out = run(source);
    assert_eq!(
        (out.output.as_str(), out.error.as_deref()),
        (output, None),
        "{source}"
    );
}

fn fails(source: &str, output: &str, error: &str) {
    let out = run(source);
    assert_eq!(
        (out.output.as_str(), out.error.as_deref()),
        (output, Some(error)),
        "{source}"
    );
}

#[test]
fn arithmetic() {
    prints("print 1 + 2 * 3 - 4, (1 + 2) * 3, 10 - 3 - 2;", "3 9 5\n");
    prints(
        "print 7 / 2, -7 / 2, 7 % 3, -7 % 3, 7 % -3;",
        "3 -3 1 -1 1\n",
    );
    prints("print - 2 * 3, --5, 2 - -2;", "-6 5 4\n");
    prints(
        "print 9223372036854775807, -9223372036854775807 - 1;",
        "9223372036854775807 -9223372036854775808\n",
    );
}

#[test]
fn logic_and_comparison() {
    prints("print 1 < 2 and 2 < 1 or true;", "true\n");
    prints("print not true == false, not (1 == 2);", "true true\n");
    prints(
        "print 1 < 2 == true, \"a\" < \"b\", \"Z\" < \"a\", \"ab\" <= \"a\";",
        "true true true false\n",
    );
    prints(
        "print false and 1, true or nope, 1 == \"1\", nil == nil, nil == false;",
        "false true false true false\n",
    );
}

#[test]
fn strings() {
    prints(r#"print "a" + "b", "x\n\"y\\";"#, "ab x\n\"y\\\n");
    prints("print \"a\nb\", len(\"äöü\"), \"äöü\"[1];", "a\nb 3 ö\n");
    prints(
        "let u = \"ä\"; print u + u, u == \"ä\", \"// no\"; // yes",
        "ää true // no\n",
    );
}

#[test]
fn lists() {
    prints(
        "let a = [1, [2, \"x\"], nil]; print a, a[1][1], len(a), [];",
        "[1, [2, \"x\"], nil] x 3 []\n",
    );
    prints(
        "let a = [1]; let b = a; push(b, 2); b[0] = 9; print a, a == [9, 2], a != b;",
        "[9, 2] true false\n",
    );
    prints(
        "let a = [1]; let b = a + [2]; push(a, 3); print a, b;",
        "[1, 3] [1, 2]\n",
    );
    prints(
        "let a = [[0], 1]; a[0][0] = \"q\\\"\"; print a, str(a) + \"!\";",
        "[[\"q\"\"], 1] [[\"q\"\"], 1]!\n",
    );
}

#[test]
fn control_flow() {
    prints(
        "let i = 0; while true { i = i + 1; if i == 2 { continue; } if i > 4 { break; } print i; }",
        "1\n3\n4\n",
    );
    prints(
        "fn f(x) { if x < 0 { return \"neg\"; } else if x == 0 { return \"zero\"; } else { return \"pos\"; } } print f(-1), f(0), f(1);",
        "neg zero pos\n",
    );
    prints(
        "let i = 0; while i < 2 { let j = 0; while true { j = j + 1; if j == 3 { break; } } print i, j; i = i + 1; }",
        "0 3\n1 3\n",
    );
}

#[test]
fn functions() {
    prints(
        "fn f() {} fn g() { return; } print f(), g(), f, fn() {}, len, f == f;",
        "nil nil <fn f> <fn> <fn len> false\n",
    );
    prints(
        "fn fib(n) { if n < 2 { return n; } return fib(n - 1) + fib(n - 2); } print fib(20);",
        "6765\n",
    );
    prints(
        "print fn(a, b) { return a - b; }(5, 3), [len][0](\"abc\");",
        "2 3\n",
    );
    prints(
        "let g = fn() {}; print g; fn h() { while true { return 7; } } print h();",
        "<fn>\n7\n",
    );
    prints(
        "fn even(n) { if n == 0 { return true; } return odd(n - 1); } let odd = nil; print 1;",
        "1\n",
    );
}

#[test]
fn closures_and_scope() {
    prints(
        "fn counter() { let n = 0; return fn() { n = n + 1; return n; }; } let a = counter(); let b = counter(); a(); print a(), b();",
        "2 1\n",
    );
    prints(
        "let fs = []; let i = 0; while i < 3 { let j = i; push(fs, fn() { return j; }); i = i + 1; } print fs[0](), fs[1](), fs[2]();",
        "0 1 2\n",
    );
    prints(
        "let x = 1; fn f() { return x; } let x = 2; print f(), x;",
        "1 2\n",
    );
    prints("let x = 1; fn f() { return x; } x = 2; print f();", "2\n");
    prints(
        "let x = 1; if true { let x = x + 1; print x; x = 5; } print x;",
        "2\n1\n",
    );
    prints(
        "let len = 3; print len; fn str(x) { return x; } print str(1) + 1;",
        "3\n2\n",
    );
    prints("fn f(x) { let x = x + 1; return x; } print f(1);", "2\n");
}

#[test]
fn a_name_added_later_is_not_seen_by_an_earlier_function() {
    fails(
        "fn f() { return y; }\nlet y = 1;\nf();",
        "",
        "line 1: undefined variable y",
    );
}

#[test]
fn deep_recursion() {
    prints(
        "fn f(n) { if n == 0 { return 0; } return 1 + f(n - 1); } print f(10000);",
        "10000\n",
    );
}

#[test]
fn order_of_evaluation() {
    let log = "fn t(x) { print x; return x; }";
    prints(&format!("{log} t(1) + t(2) * t(3);"), "1\n2\n3\n");
    prints(
        &format!(
            "{log} let a = [0, 0]; fn l() {{ print \"l\"; return a; }} l()[t(1)] = t(5); print a;"
        ),
        "l\n1\n5\n[0, 5]\n",
    );
    fails("nope(nada);", "", "line 1: undefined variable nope");
    fails("1(nada);", "", "line 1: undefined variable nada");
}

#[test]
fn type_errors() {
    for source in [
        "1\n+ \"a\";",
        "nil\n- 1;",
        "[1]\n< [2];",
        "true\nand 1;",
        "1\nor true;",
        "\nif 1 { }",
        "\nwhile nil { }",
        "\n-\"a\";",
        "\nnot 1;",
        "1\n(2);",
        "nil\n[0];",
        "[1]\n[\"0\"];",
        "\"abc\"\n[0] = \"x\";",
        "len\n(5);",
        "push\n(\"a\", 1);",
    ] {
        fails(source, "", "line 2: type error");
    }
}

#[test]
fn other_errors() {
    fails("print 1;\nprint x;", "1\n", "line 2: undefined variable x");
    fails("\n\nx = 1;", "", "line 3: undefined variable x");
    fails(
        "if true { let y = 1; }\ny;",
        "",
        "line 2: undefined variable y",
    );
    fails("fn f(a) {}\nf();", "", "line 2: wrong number of arguments");
    fails("len(\n1, 2);", "", "line 1: wrong number of arguments");
    fails("let a = [1];\na[1];", "", "line 2: index out of range");
    fails("let a = [1];\na[-1] = 2;", "", "line 2: index out of range");
    fails("\"ä\"\n[1];", "", "line 2: index out of range");
    fails("1\n/ 0;", "", "line 2: division by zero");
    fails("1 % 0;", "", "line 1: division by zero");
    fails("9223372036854775807\n+ 1;", "", "line 2: overflow");
    fails(
        "let m = -9223372036854775807 - 1;\nm / -1;",
        "",
        "line 2: overflow",
    );
    fails(
        "let m = -9223372036854775807 - 1;\n\n-m;",
        "",
        "line 3: overflow",
    );
}

#[test]
fn an_error_in_a_called_function_has_its_own_line() {
    fails(
        "fn f() {\n  return 1 / 0;\n}\nprint \"a\";\nf();",
        "a\n",
        "line 2: division by zero",
    );
}

#[test]
fn syntax_errors() {
    for source in [
        "print 1;\nlet = 2;",
        "print 1\nprint 2;",
        "\nbreak;",
        "\nreturn 1;",
        "while true {\nfn f() { break; } }",
        "\nprint;",
        "1 +\n;",
        "\n[1, ];",
        "\nf(1, );",
        "\n1 = 2;",
        "\n9223372036854775808;",
        "\n\"a\\t\";",
        "\n\"open\n\n",
        "\n@;",
        "if true {\nprint 1;",
        "\nlet if = 1;",
        "\n} ",
        "f()\n= 1;",
    ] {
        fails(source, "", "line 2: syntax error");
    }
}

#[test]
fn a_larger_program() {
    prints(
        r#"
// Sort, then join.
fn sort(list) {
    let i = 1;
    while i < len(list) {
        let j = i;
        while j > 0 and list[j] < list[j - 1] {
            let t = list[j];
            list[j] = list[j - 1];
            list[j - 1] = t;
            j = j - 1;
        }
        i = i + 1;
    }
    return list;
}
fn map(list, f) {
    let out = [];
    let i = 0;
    while i < len(list) { push(out, f(list[i])); i = i + 1; }
    return out;
}
fn join(list, by) {
    let out = "";
    let i = 0;
    while i < len(list) {
        if i > 0 { out = out + by; }
        out = out + str(list[i]);
        i = i + 1;
    }
    return out;
}
let data = [5, 3, 9, -1, 3];
print join(map(sort(data), fn(x) { return x * x; }), "-");
print sort(["pear", "Apple", "fig"]), data[0];
"#,
        "1-9-9-25-81\n[\"Apple\", \"fig\", \"pear\"] -1\n",
    );
}
