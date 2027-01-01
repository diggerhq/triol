#!/usr/bin/env python3
"""Negative control: change one string index (a cluster) in one case of a reference dump.
usage: mutate.py <reference.json> <case-id> > mutated.json"""
import json, sys
data = json.load(open(sys.argv[1]))
case = next(c for c in data if c["case"] == sys.argv[2])
run = case["runs"][0]
# Merge the second glyph's cluster into the first's, as a grapheme-level shaper would.
run["idx"][1] = run["idx"][0]
json.dump(data, sys.stdout)
