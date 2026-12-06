`xlsx_set_cells` writes under the host's write policies and declared tables: a cell outside a policy is refused
(`not_writable`), a formula where a policy writes none (`formulas_not_allowed`), and a cell of a declared table's free
capacity rows (`capacity_row`). On a protected sheet, unlocked cells are written and locked ones refused
(`protected`), the refusal listing the sheet's unlocked cells, as Excel measured.
