# Pebble

## Text

- Whitespace separates tokens and is otherwise ignored. `//` starts a comment that
  runs to the end of the line.
- Names are ASCII letters, digits and `_`, and do not start with a digit.
- Keywords: `let fn return if else while break continue print and or not true false nil`.
- Integers are decimal digits. One that does not fit in 64 signed bits is a syntax
  error.
- Strings are in double quotes and may span lines. The escapes are `\n`, `\"` and
  `\\`; any other backslash is a syntax error.

## Values

Integers (64-bit signed), strings, booleans, `nil`, lists and functions. Lists are
references: after `let b = a;` both names mean the same list.

## Statements

```
let NAME = EXPR;
NAME = EXPR;                       assigns to an existing variable
EXPR[EXPR] = EXPR;                 sets a list element
EXPR;
print EXPR, EXPR, ...;             one or more, separated by one space, then a newline
if EXPR { ... } else if EXPR { ... } else { ... }
while EXPR { ... }
break; continue;                   only in a loop
fn NAME(A, B) { ... }              the same as let NAME = fn(A, B) { ... };
return EXPR;  return;              only in a function; the second returns nil
```

A `break`, `continue` or `return` in the wrong place is a syntax error on its line. A
loop outside a function does not count for `break` inside the function.

A statement that starts with `fn NAME` declares a function. The function can call
itself.

A block is a scope, and each pass of a loop body is a new one. A function call is a
new scope inside the scope where the function was created, so functions can read and
assign the variables around them, also after that block has ended. `let` always makes a
new variable, which hides an earlier one with the same name. A function keeps using
the variable that was visible where it was created. The value of a `let` is evaluated
before its variable exists, except that `fn NAME` sees itself.

A function that ends without `return` returns `nil`. Calls nested 10,000 deep must
work.

## Expressions

From loosest to tightest. Binary operators group to the left.

| | |
|---|---|
| `or` | |
| `and` | |
| `== != < <= > >=` | |
| `+ -` | |
| `* / %` | |
| `- not` | before a value |
| `f(a, b)` `x[i]` | after a value |

The rest: literals, names, `(EXPR)`, lists such as `[1, 2]` and `[]`, and functions
such as `fn(a) { return a; }`. No trailing commas.

- Operands are evaluated from left to right. For a call that is the function, then
  its arguments; for `x[i] = v` it is `x`, `i`, then `v`.
- `or` and `and` need booleans and skip the right side when the left side decides.
- `not` needs a boolean, `-` before a value an integer.
- `+` adds two integers, joins two strings, or joins two lists into a new list.
- `- * / %` need integers. Division rounds toward zero, and `%` has the sign of the
  left side.
- `<`, `<=`, `>` and `>=` compare two integers or two strings (by code points).
- `==` and `!=` take any values. Values of different types are not equal. Lists are
  equal if their elements are. A function is not equal to anything, not even itself.
- `x[i]` gives an element of a list, or a character of a string as a string. The
  first one is 0.

## Built-in functions

They are ordinary variables in a scope around the program.

- `len(x)`: the elements of a list or the characters of a string.
- `push(list, x)`: adds to the end of the list and returns `nil`.
- `str(x)`: the text `print` would show for it.

## Printing

Integers in decimal, `true`, `false`, `nil`, and strings as they are. Lists look like
`[1, "a", [nil]]`: strings inside a list are in double quotes, without escapes. Functions
are `<fn NAME>`, or `<fn>` if created without a name; built-in ones are `<fn len>`.

## Errors

An error ends the program. The message is `line N: ` followed by one of these. N is
the line of the token named here.

| Message | When | Token |
|---|---|---|
| `syntax error` | The text is not a program. Nothing runs. | The first token that does not fit. For a bad string, its opening quote |
| `undefined variable NAME` | Reading or assigning a name that is not there | The name |
| `type error` | An operator with the wrong types | The operator |
| | A condition that is not a boolean | `if` or `while` |
| | Calling something that is not a function | `(` |
| | Indexing something else than a list or string, setting an element of something else than a list, or an index that is not an integer | `[` |
| | A built-in function given the wrong type | `(` |
| `wrong number of arguments` | A call with too many or too few | `(` |
| `index out of range` | Also for a negative index | `[` |
| `division by zero` | `/` or `%` | The operator |
| `overflow` | A result that does not fit in 64 bits | The operator |

For `and` and `or`, the operator is also the token when the right side is not a
boolean. A program that ends too early is a syntax error on the line of its last token.
