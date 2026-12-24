# invoice

Rules:

1. Amounts are whole cents in an `i64`. A credit note has negative quantities.
2. Rates are basis points: 1900 is 19%.
3. A line's net amount is quantity times unit price, less its discount.
4. The discount and the tax are each rounded to the nearest cent, per line. Half a
   cent is rounded away from zero, so a credit note mirrors its invoice exactly.
5. Tax is charged on the net amount, after the discount.
6. The total is the sum of the rounded net amounts and the rounded taxes.
7. Amounts are printed with two decimals and a leading minus sign if negative:
   `5.05`, `-0.50`.
