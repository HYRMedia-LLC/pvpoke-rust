# Sort scores with NaN

Sort scores that can contain NaN and get one result for every input order.

## Sub-features

- `order-nan` puts NaN below every number.

## How to get to it (user POV)

Call `teamranker::cmp_f64` in `sort_by`.

## Driving it with drive-api.sh

Preconditions: The doctor check passes.

- **Sort each input order.** Run `.agents/skills/verify/drive-api.sh`. `shared.txt` shows `5040 input orders` of seven
  values, two of them NaN, and one sorted list with the NaN values first.
- **Sort a long list.** `shared.txt` shows `5000 values with NaN in order: true`. The sort of a long list can panic if the
  order is not consistent.

## Gotchas

`partial_cmp(..).unwrap_or(Equal)` is not a consistent order. Do not use it as the reference.
