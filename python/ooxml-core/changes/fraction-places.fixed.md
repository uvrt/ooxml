- A number format or `TEXT` code with 64 or more digit places after a fraction's slash no longer runs without end for
  some small values, and one of 20 or more shows the fraction of 19 places, its places filled out.
- A fixed denominator of more than 19 digits (`# ?/1000...`) shows as one a cell cannot show, as any other whose
  numerator is past 32,767, and a number format code of more than 65,535 places no longer fails.
- A number format code with a very long run of commas is read in one pass; 100,000 of them took 20 seconds for each value.
